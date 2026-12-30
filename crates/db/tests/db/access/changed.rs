//! What a change of access answers, and who is meant by a name or an address.

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessLevel, ApiErrorCode, GivenLevel, GrantChange, GrantWish, Grantee, LevelSet, LevelsChange,
    RestrictKeep, Sharee, UserId,
};
use zettel_db::DbError;
use zettel_test_support::fixtures::{Actor, PageWorld, Tree};

use super::{person, remove, set};
use crate::support::{scope, world};
use crate::tenancy::{code, tenant_rows};

/// Whose level has changed, and from what to what.
type Change = (UserId, GivenLevel, GivenLevel);

fn told(readers: Option<LevelsChange>) -> Result<(LevelsChange, [Vec<Change>; 2])> {
    let readers = readers.context("nothing about the readers")?;
    let lines = [&readers.more, &readers.less].map(|side| {
        let lines = side.people.iter();
        lines
            .map(|it| (it.person.user_id, it.before, it.after))
            .collect()
    });
    Ok((readers, lines))
}

/// The same after a change to one line, with what whoever it was about can do now.
fn told_of(set: LevelSet) -> Result<(GivenLevel, LevelsChange, [Vec<Change>; 2])> {
    let now = set.now.context("nothing about the line")?;
    let (readers, lines) = told(Some(now.readers))?;
    Ok((now.level, readers, lines))
}

fn wish(who: Sharee, level: AccessLevel) -> GrantWish {
    let change = GrantChange::Set { level };
    GrantWish { who, change }
}

fn by_email(actor: &Actor) -> Result<Sharee> {
    Ok(Sharee::Email(actor.email.clone().try_into()?))
}

fn by_name(name: &str) -> Result<Sharee> {
    Ok(Sharee::Person(name.to_owned().try_into()?))
}

#[tokio::test]
async fn a_change_says_who_can_do_more_and_who_can_do_less() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let guest = person(&world.a.guest);
    let (none, view, edit) = (GivenLevel::None, GivenLevel::View, GivenLevel::Edit);

    let shared = set(guest, AccessLevel::View);
    let shared = db.set_page_grant(&owner, pages.root, shared).await?;
    let (level, readers, lines) = told_of(shared)?;
    assert_eq!((level, readers.after), (view, readers.before + 1));
    assert_eq!(lines, [vec![(world.a.guest.id, none, view)], vec![]]);
    // As many can open it as before, and one of them can do more.
    let raised = set(guest, AccessLevel::Edit);
    let raised = db.set_page_grant(&owner, pages.root, raised).await?;
    let (level, readers, lines) = told_of(raised)?;
    assert_eq!((level, readers.after), (edit, readers.before));
    assert_eq!(lines, [vec![(world.a.guest.id, view, edit)], vec![]]);
    // The same again changes nothing, and says so.
    let again = set(guest, AccessLevel::Edit);
    let again = db.set_page_grant(&owner, pages.root, again).await?;
    let (level, _, lines) = told_of(again)?;
    assert_eq!((level, lines), (edit, [vec![], vec![]]));

    let alone = db.restrict_page(&owner, pages.root, RestrictKeep::OnlyMe);
    let (readers, [more, less]) = told(alone.await?.readers)?;
    assert_eq!((readers.after, more), (1, vec![]));
    assert!(less.contains(&(world.a.guest.id, edit, none)), "{less:?}");
    assert!(less.contains(&(world.a.member.id, edit, none)), "{less:?}");
    let inherits = db.inherit_page_access(&owner, pages.root).await?;
    let (_, [more, less]) = told(inherits.readers)?;
    assert!(more.contains(&(world.a.member.id, none, edit)), "{more:?}");
    assert_eq!(less, []);

    let in_space = set(guest, AccessLevel::View);
    let in_space = db.set_space_grant(&owner, pages.team.id, in_space).await?;
    let (_, _, lines) = told_of(in_space)?;
    assert_eq!(lines, [vec![(world.a.guest.id, none, view)], vec![]]);
    test_db.close().await
}

/// Nobody is told that somebody has no access who still has it by another way.
#[tokio::test]
async fn the_answer_says_what_somebody_still_can_do_without_a_line_of_their_own() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let pages = PageWorld::create(&test_db, a).await?;
    let tree = Tree::new(&test_db, a);
    let owner = scope(&db, &a.owner, a.id).await?;
    let member = scope(&db, &a.member, a.id).await?;
    let (none, view, comment, edit) = (
        GivenLevel::None,
        GivenLevel::View,
        GivenLevel::Comment,
        GivenLevel::Edit,
    );
    let group_id = a.group_of(&test_db, "Crew", &[&a.guest]).await?;
    let (crew, guest) = (Grantee::Group { group_id }, person(&a.guest));
    let nothing = [vec![], vec![]];

    // A restricted page that they read through a group, with a line of their own and without one.
    tree.grant(pages.restricted_list, crew, AccessLevel::View)
        .await?;
    let kept = db.set_page_grant(&member, pages.restricted, remove(guest));
    let (level, _, lines) = told_of(kept.await?)?;
    assert_eq!((level, &lines), (view, &nothing));
    let raised = set(guest, AccessLevel::Comment);
    let raised = db.set_page_grant(&member, pages.restricted, raised).await?;
    assert_eq!(told_of(raised)?.0, comment);
    let kept = db.set_page_grant(&member, pages.restricted, remove(guest));
    let (level, _, lines) = told_of(kept.await?)?;
    let less = vec![(a.guest.id, comment, view)];
    assert_eq!((level, lines), (view, [vec![], less]));
    // Less than the group gives does not take anything away either.
    tree.grant(pages.extended_list, crew, AccessLevel::Edit)
        .await?;
    let lowered = set(guest, AccessLevel::View);
    let lowered = db.set_page_grant(&owner, pages.extended, lowered).await?;
    assert_eq!(told_of(lowered)?.0, edit);
    let kept = db.set_page_grant(&owner, pages.extended, remove(guest));
    let (level, _, lines) = told_of(kept.await?)?;
    assert_eq!((level, &lines), (edit, &nothing));

    // A space that they read through everyone.
    let admin = person(&a.admin);
    let kept = db.set_space_grant(&owner, pages.team.id, remove(admin));
    let (level, _, lines) = told_of(kept.await?)?;
    assert_eq!((level, &lines), (edit, &nothing));
    // A line on a page that says what the space gives anyway.
    let same = set(admin, AccessLevel::Edit);
    db.set_page_grant(&owner, pages.root, same).await?;
    let kept = db.set_page_grant(&owner, pages.root, remove(admin)).await?;
    let (level, _, lines) = told_of(kept)?;
    assert_eq!((level, &lines), (edit, &nothing));

    // And a group whose line was all that it had.
    let gone = db.set_page_grant(&member, pages.restricted, remove(crew));
    assert_eq!(told_of(gone.await?)?.0, none);
    test_db.close().await
}

/// They are told that it is done, and nothing about something that they cannot open any more.
#[tokio::test]
async fn whoever_gives_up_their_own_access_hears_no_more_about_it() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let admin = person(&world.a.admin);
    let full = set(admin, AccessLevel::Full);
    db.set_page_grant(&member, pages.restricted, full).await?;
    let less = set(person(&world.a.member), AccessLevel::Full);
    let same = db.set_page_grant(&member, pages.restricted, less).await?;
    assert_eq!(told_of(same)?.0, GivenLevel::Full);
    let gone = remove(person(&world.a.member));
    let gone = db.set_page_grant(&member, pages.restricted, gone).await?;
    assert_eq!(gone, LevelSet { now: None });
    let page = db
        .page_access(&member, pages.restricted, AccessLevel::View)
        .await;
    assert_eq!(code(page), Some(ApiErrorCode::NotFound));
    test_db.close().await
}

#[tokio::test]
async fn a_member_is_found_by_their_address_and_by_their_whole_name() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let rename = async |actor: &Actor, name: &str| {
        let sql = "UPDATE users SET display_name = $2 WHERE id = $1";
        let renamed = sqlx::query(sql).bind(actor.id.0).bind(name);
        renamed.execute(test_db.pool()).await
    };
    rename(&world.a.guest, "Gus Example").await?;
    rename(&world.outsider, "Olga").await?;
    let share = async |who| {
        db.set_page_grant(&owner, pages.root, wish(who, AccessLevel::View))
            .await
    };
    for who in [by_email(&world.a.guest)?, by_name("gus example")?] {
        db.set_page_grant(&owner, pages.root, remove(person(&world.a.guest)))
            .await?;
        let (_, _, [more, _]) = told_of(share(who.clone()).await?)?;
        assert_eq!(more.len(), 1, "{who:?}");
        assert_eq!(more[0].0, world.a.guest.id, "{who:?}");
    }

    let before = tenant_rows(&test_db, world.a.id).await?;
    let refused = async |who, field| {
        let Err(DbError::RefusedNamed { refusal, named }) = share(who).await else {
            anyhow::bail!("it was not refused by what it is called");
        };
        assert_eq!(named.field(), field, "{named:?}");
        anyhow::Ok((refusal.code, named.says(refusal)))
    };
    // Somebody who is not in the workspace looks like nobody.
    let (elsewhere, _) = refused(by_email(&world.outsider)?, "email").await?;
    assert_eq!(elsewhere, ApiErrorCode::NotFound);
    let (_, nobody) = refused(by_name("Olga")?, "person").await?;
    assert!(!nobody.contains('@'), "{nobody}");
    // A part of a name is not enough, and says who can be meant.
    let (part, listed) = refused(by_name("Gus")?, "person").await?;
    assert_eq!(part, ApiErrorCode::NotFound);
    assert!(listed.contains(&world.a.guest.email), "{listed}");
    // Two of the same name.
    rename(&world.a.admin, "gus example").await?;
    let (several, listed) = refused(by_name("Gus Example")?, "person").await?;
    assert_eq!(several, ApiErrorCode::BadRequest);
    for actor in [&world.a.guest, &world.a.admin] {
        assert!(listed.contains(&actor.email), "{listed}");
    }
    assert_eq!(tenant_rows(&test_db, world.a.id).await?, before);

    // Whoever may not share it learns nothing about names.
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let wish = wish(by_name("Nobody")?, AccessLevel::View);
    let refused = db.set_page_grant(&member, pages.root, wish).await;
    assert_eq!(code(refused), Some(ApiErrorCode::Forbidden));
    test_db.close().await
}
