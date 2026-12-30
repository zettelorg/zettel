//! Letting a page stand alone, and letting it follow what is above it.

use std::collections::BTreeMap;

use anyhow::Result;
use proptest::prelude::*;
use proptest::strategy::ValueTree as _;
use proptest::test_runner::TestRunner;
use zettel_api::{
    AccessLevel, GivenLevel, Grantee, LevelSet, PageId, ParentRef, RestrictKeep, SharingMode,
    WorkspaceRole,
};
use zettel_db::{Committed, Db, PageSet, Readers, Scope, WorkspaceSignal};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, Fixture, PageWorld, Tree, World};

use super::{person, remove, sees, set};
use crate::support::{scope, world};
use crate::tenancy::{announced, code, log};

/// What everybody in the workspace can open.
async fn everybody(
    test_db: &TestDb,
    db: &Db,
    world: &World,
) -> Result<BTreeMap<String, Vec<String>>> {
    let a = &world.a;
    let mut all = BTreeMap::new();
    for actor in [&a.owner, &a.admin, &a.member, &a.guest, &world.both] {
        let reader = scope(db, actor, a.id).await?;
        all.insert(actor.email.clone(), sees(test_db, db, &reader).await?);
    }
    Ok(all)
}

/// The admin has full access to `Board` and everything below it. There is every kind of grant there, on
/// the space and on the page that is restricted, and a chain of three lists.
async fn board(test_db: &TestDb, a: &Fixture, pages: &PageWorld) -> Result<PageId> {
    let tree = Tree::new(test_db, a);
    let below = |page_id| ParentRef::Page { page_id };
    let crew = a.group_of(test_db, "Crew", &[&a.guest, &a.owner]).await?;
    let crew = Grantee::Group { group_id: crew };
    tree.grant(pages.closed.list, Grantee::Everyone, AccessLevel::View)
        .await?;
    tree.grant(pages.shared_list, crew, AccessLevel::Comment)
        .await?;
    // The same two again: less here than on the list below it, or below that.
    tree.grant(pages.closed.list, crew, AccessLevel::View)
        .await?;
    tree.grant(pages.shared_list, person(&a.owner), AccessLevel::View)
        .await?;
    let page = tree.page(below(pages.shared), "Agenda").await?;
    let own = tree.extend(page).await?;
    tree.grant(own, crew, AccessLevel::View).await?;
    tree.grant(own, person(&a.owner), AccessLevel::Edit).await?;
    let inheriting = tree.page(below(page), "Item").await?;
    tree.page(below(inheriting), "Point").await?;
    let adding = tree.page(below(page), "Adding").await?;
    tree.grant(
        tree.extend(adding).await?,
        person(&a.guest),
        AccessLevel::Edit,
    )
    .await?;
    let alone = tree.page(below(page), "Alone").await?;
    tree.grant(
        tree.restrict(alone).await?,
        person(&a.member),
        AccessLevel::Full,
    )
    .await?;
    Ok(page)
}

#[tokio::test]
async fn keeping_the_current_people_changes_nothing_for_anybody() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let page = board(&test_db, &world.a, &pages).await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let before = everybody(&test_db, &db, &world).await?;
    // Extending, inheriting, extending again, and one that stands alone already.
    for page in [page, pages.shared, page] {
        db.restrict_page(&admin, page, RestrictKeep::CurrentPeople)
            .await?;
        let access = db.page_access(&admin, page, AccessLevel::Full).await?;
        assert_eq!(access.list().mode(), SharingMode::Restricted);
        assert_eq!(everybody(&test_db, &db, &world).await?, before);
    }
    // It stands alone now: whoever comes to the space later does not come to the page.
    let guest = scope(&db, &world.a.guest, world.a.id).await?;
    let everyone = set(Grantee::Everyone, AccessLevel::Edit);
    db.set_space_grant(&admin, pages.closed.id, everyone)
        .await?;
    let board = set(person(&world.a.guest), AccessLevel::Edit);
    db.set_space_grant(&admin, pages.closed.id, board).await?;
    let mut expected = before[&world.a.guest.email].clone();
    expected.retain(|line| line != "space Board view");
    expected.push("space Board edit".to_owned());
    expected.sort();
    let mut now = sees(&test_db, &db, &guest).await?;
    now.sort();
    assert_eq!(now, expected);
    test_db.close().await
}

#[tokio::test]
async fn only_me_leaves_nobody_else() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let page = board(&test_db, &world.a, &pages).await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let before = everybody(&test_db, &db, &world).await?;
    let mut signals = db.signals();
    let own = db.page_access(&admin, page, AccessLevel::View).await?;
    let own = own.list().effective();
    db.restrict_page(&admin, page, RestrictKeep::OnlyMe).await?;
    let after = everybody(&test_db, &db, &world).await?;
    let gone = |who: &Actor, titles: &[&str]| {
        let was = before[&who.email].iter();
        let left = was.filter(|line| !titles.iter().any(|title| line.starts_with(title)));
        left.cloned().collect::<Vec<_>>()
    };
    // Pages with a list of their own keep whom that names, and nobody from above.
    for (who, titles) in [
        (&world.a.owner, vec!["Agenda", "Item", "Point", "Adding"]),
        (&world.a.member, vec!["Agenda", "Item", "Point", "Adding"]),
        (&world.a.guest, vec!["Agenda", "Item", "Point"]),
        (&world.both, vec!["Agenda", "Item", "Point", "Adding"]),
        (&world.a.admin, vec![]),
    ] {
        assert_eq!(after[&who.email], gone(who, &titles), "{}", who.email);
    }
    // The list was the page's own already, so no page has another one now.
    let told = Committed::Workspace {
        id: world.a.id,
        signals: vec![WorkspaceSignal::AccessChanged(Readers::Of(vec![own]))],
    };
    assert_eq!(announced(&mut signals), [told]);
    assert!(
        log(&test_db, world.a.id).await?.is_empty(),
        "an admin does not learn of it"
    );

    let shared = db
        .page_access(&admin, pages.shared, AccessLevel::View)
        .await?;
    let before_that = shared.list().effective();
    db.restrict_page(&admin, page, RestrictKeep::OnlyMe).await?;
    assert_eq!(everybody(&test_db, &db, &world).await?, after, "again");
    drop(announced(&mut signals));
    db.inherit_page_access(&admin, page).await?;
    let told = announced(&mut signals);
    let Some(Committed::Workspace { signals: told, .. }) = told.first() else {
        anyhow::bail!("nothing was announced");
    };
    let Some(WorkspaceSignal::Pages(PageSet::Changed {
        after: list,
        page_ids,
        ..
    })) = told.first()
    else {
        anyhow::bail!("{told:?}");
    };
    assert_eq!((*list, page_ids.len()), (before_that, 3));
    let touched = Readers::Of(vec![own, before_that]);
    assert_eq!(told.last(), Some(&WorkspaceSignal::AccessChanged(touched)));
    test_db.close().await
}

/// Whoever used one of them would be back on the page.
#[tokio::test]
async fn only_me_ends_the_open_invites_to_the_page_and_to_what_goes_with_it() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let page = board(&test_db, &world.a, &pages).await?;
    let tree = Tree::new(&test_db, &world.a);
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let by = "SELECT p.title FROM invites i JOIN pages p ON p.id = i.page_id ORDER BY 1";
    let titled = "SELECT id FROM pages WHERE title = $1";
    for title in ["Minutes", "Agenda", "Point", "Adding", "Alone"] {
        let page: uuid::Uuid = sqlx::query_scalar(titled)
            .bind(title)
            .fetch_one(test_db.pool())
            .await?;
        // The one to `Alone` is made by somebody who has full access there.
        let maker = if title == "Alone" {
            &world.a.member
        } else {
            &world.a.admin
        };
        tree.invite(PageId(page), AccessLevel::View, maker).await?;
    }
    db.restrict_page(&admin, page, RestrictKeep::CurrentPeople)
        .await?;
    assert_eq!(
        test_db.texts(by, &[]).await?.len(),
        6,
        "nobody has lost anything"
    );
    db.restrict_page(&admin, page, RestrictKeep::OnlyMe).await?;
    let left: Vec<_> = test_db
        .texts(by, &[])
        .await?
        .into_iter()
        .flatten()
        .collect();
    assert_eq!(left, ["Adding", "Alone", "Minutes", "Salaries"]);
    test_db.close().await
}

#[tokio::test]
async fn a_page_that_inherits_opens_for_whoever_can_open_what_is_above() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let guest = scope(&db, &world.a.guest, world.a.id).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let view = set(person(&world.a.guest), AccessLevel::View);
    db.set_page_grant(&member, pages.restricted, view).await?;
    let line = async |who: &Scope| -> Result<Option<String>> {
        let seen = sees(&test_db, &db, who).await?;
        Ok(seen.into_iter().find(|line| line.starts_with("Salaries")))
    };
    let lines = [
        line(&member).await?,
        line(&guest).await?,
        line(&owner).await?,
    ];
    let some = |line: &str| Some(line.to_owned());
    assert_eq!(lines, [some("Salaries full"), some("Salaries view"), None]);
    db.inherit_page_access(&member, pages.restricted).await?;
    let lines = [
        line(&member).await?,
        line(&guest).await?,
        line(&owner).await?,
    ];
    assert_eq!(lines, [some("Salaries edit"), None, some("Salaries full")]);
    let gone = "SELECT id::text FROM access_lists WHERE id = $1::uuid";
    let list = pages.restricted_list.0.to_string();
    assert_eq!(test_db.texts(gone, &[&list]).await?, []);
    // Twice is the same as once, for somebody who still has full access.
    db.inherit_page_access(&owner, pages.restricted).await?;
    test_db.close().await
}

/// One change of access, by somebody and to something out of what there is.
#[derive(Debug, Clone)]
enum Step {
    Set(usize, AccessLevel),
    Remove(usize),
    Restrict(RestrictKeep),
    Inherit,
}

impl Step {
    /// What somebody can do after it, if it was about one of these people, who are the first that it can be about.
    fn left_with(&self, among: usize, can: &[Option<AccessLevel>]) -> Option<GivenLevel> {
        match self {
            Self::Set(who, _) | Self::Remove(who) => {
                can.get(who % among).map(|level| GivenLevel::from(*level))
            }
            Self::Restrict(_) | Self::Inherit => None,
        }
    }
}

/// What the answer to a change of one line says that its person can do.
fn said(set: LevelSet) -> Option<GivenLevel> {
    set.now.map(|now| now.level)
}

fn steps(count: usize) -> Result<Vec<(usize, usize, Step)>> {
    let level = prop::sample::select(AccessLevel::ALL.to_vec());
    let step = prop_oneof![
        4 => (any::<usize>(), level).prop_map(|(who, level)| Step::Set(who, level)),
        2 => any::<usize>().prop_map(Step::Remove),
        1 => Just(Step::Restrict(RestrictKeep::CurrentPeople)),
        1 => Just(Step::Restrict(RestrictKeep::OnlyMe)),
        1 => Just(Step::Inherit),
    ];
    let all = prop::collection::vec((any::<usize>(), any::<usize>(), step), count);
    let tree = all.new_tree(&mut TestRunner::deterministic());
    Ok(tree
        .map_err(|reason| anyhow::anyhow!("{reason}"))?
        .current())
}

/// Whatever people do with each other's pages: only somebody with full access changes anything, nobody
/// who is not named by a change gains anything by it but through the page above, and at the end of each
/// step somebody has full access to every page. The answer to a change of one line says what its person can do then.
#[tokio::test]
async fn random_changes_never_leave_a_page_without_full_access_or_change_one_without_it()
-> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let tree = Tree::new(&test_db, a);
    let below = |page_id| ParentRef::Page { page_id };
    let space = tree.team_space("General").await?;
    tree.grant(space.list, Grantee::Everyone, AccessLevel::Edit)
        .await?;
    tree.grant(space.list, person(&a.owner), AccessLevel::Full)
        .await?;
    let top = tree.page(space.top(), "top").await?;
    let left = tree.page(below(top), "left").await?;
    let right = tree.page(below(top), "right").await?;
    let deep = tree.page(below(left), "deep").await?;
    let pages = [top, left, right, deep];
    let dan = a.person(&test_db, "Dan", WorkspaceRole::Member).await?;
    let group_id = a.group_of(&test_db, "Crew", &[&a.guest, &a.member]).await?;
    let people = [&a.owner, &a.admin, &a.member, &a.guest, &dan];
    let mut grantees: Vec<Grantee> = people.iter().map(|actor| person(actor)).collect();
    grantees.extend([Grantee::Group { group_id }, Grantee::Everyone]);
    let mut scopes = Vec::new();
    for actor in people {
        scopes.push(scope(&db, actor, a.id).await?);
    }
    let level = async |who: &Scope, page: PageId| -> Option<AccessLevel> {
        let found = db.page_access(who, page, AccessLevel::View).await;
        found.ok().map(|access| access.level())
    };
    let (mut done, mut refused) = (0, 0);
    for (who, page, step) in steps(250)? {
        let (who, page) = (&scopes[who % scopes.len()], pages[page % pages.len()]);
        let had = level(who, page).await;
        let mut before = Vec::new();
        for reader in &scopes {
            before.push(level(reader, page).await);
        }
        let outcome = match &step {
            Step::Set(to, level) => {
                let wish = set(grantees[to % grantees.len()], *level);
                db.set_page_grant(who, page, wish).await.map(said)
            }
            Step::Remove(from) => {
                let wish = remove(grantees[from % grantees.len()]);
                db.set_page_grant(who, page, wish).await.map(said)
            }
            Step::Restrict(keep) => db.restrict_page(who, page, *keep).await.map(|_| None),
            Step::Inherit => db.inherit_page_access(who, page).await.map(|_| None),
        };
        let mut after = Vec::new();
        for reader in &scopes {
            after.push(level(reader, page).await);
        }
        let what = format!(
            "{step:?} by {:?} with {had:?}: {before:?} to {after:?}",
            who.user_id()
        );
        if let Ok(told) = outcome {
            done += 1;
            let can = step.left_with(grantees.len(), &after);
            assert!(
                told.is_none() || can.is_none() || told == can,
                "{told:?}: {what}"
            );
            assert_eq!(had, Some(AccessLevel::Full), "{what}");
        } else {
            refused += 1;
            assert!(code(outcome).is_some(), "it broke: {what}");
            assert_eq!(before, after, "{what}");
        }
        if let (Step::Remove(_) | Step::Restrict(_), true) = (&step, before != after) {
            let mut each = before.iter().zip(&after).zip(&scopes);
            let nobody_gains = each.all(|((before, after), _)| after <= before);
            assert!(nobody_gains, "{what}");
        }
        for page in pages {
            let mut holders = 0;
            for reader in &scopes {
                holders += usize::from(level(reader, page).await == Some(AccessLevel::Full));
            }
            assert!(holders > 0, "nobody has full access: {what}");
        }
    }
    assert!(
        done > 40 && refused > 40,
        "{done} and {refused} prove little"
    );
    let wrong = "SELECT id::text FROM pages_with_wrong_list";
    assert_eq!(test_db.texts(wrong, &[]).await?, []);
    test_db.close().await
}

/// Whoever could read the page before is told, and that is more people than are on the new list.
#[tokio::test]
async fn restricting_announces_it_to_those_who_could_open_the_page() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    for keep in [RestrictKeep::OnlyMe, RestrictKeep::CurrentPeople] {
        let mut signals = db.signals();
        db.restrict_page(&owner, pages.root, keep).await?;
        let told = announced(&mut signals);
        let Some(Committed::Workspace { signals: told, .. }) = told.first() else {
            anyhow::bail!("nothing was announced");
        };
        let before = Readers::Of(vec![pages.team.list]);
        assert_eq!(told.last(), Some(&WorkspaceSignal::AccessChanged(before)));
        db.inherit_page_access(&owner, pages.root).await?;
    }
    test_db.close().await
}

/// It says who came with which invite, and is no way in any more.
#[tokio::test]
async fn only_me_keeps_the_invites_that_were_accepted() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let accept = "UPDATE invites SET accepted_at = now() WHERE id = $1::uuid";
    test_db
        .run(accept, &[&pages.page_invite.0.to_string()])
        .await?;
    let tree = Tree::new(&test_db, &world.a);
    tree.invite(pages.restricted, AccessLevel::View, &world.a.member)
        .await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    db.restrict_page(&member, pages.restricted, RestrictKeep::OnlyMe)
        .await?;
    let access = db
        .page_access(&member, pages.restricted, AccessLevel::Full)
        .await?;
    let left = db.page_invites(&access).await?;
    let ids: Vec<_> = left.iter().map(|invite| invite.id).collect();
    assert_eq!(ids, [pages.page_invite]);
    test_db.close().await
}
