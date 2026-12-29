//! Who answers for a public link, and what the people of the workspace see of it.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessChangeConsent, AccessLevel, ApiErrorCode, GrantChange, Grantee, MovePage, NewPage,
    PageEdit, PageOrder, ParentRef, PublicAbove, PublicLinkEnding, PublicLinkPage,
    PublicLinkSettings, PublicLinksSwitch, PublicReach, RestrictKeep, SetGrant, TokenScope,
};
use zettel_db::approval::Deed;
use zettel_db::{Db, Scope};
use zettel_test_support::fixtures::{PageWorld, PublicLinks, Tree};

use super::{
    ALONE, FOR_EVER, address, end, end_all, is_no_page, log, new_address, publish, publish_as,
    title, visitor,
};
use crate::approver::Always;
use crate::support::{eventually, refused_as, scope, token_scope, world};

/// Lets somebody do everything.
pub(super) fn full(to: &Scope) -> SetGrant {
    SetGrant {
        grantee: Grantee::User {
            user_id: to.user_id(),
        },
        change: GrantChange::Set {
            level: AccessLevel::Full,
        },
    }
}

#[tokio::test]
async fn whoever_changes_a_link_answers_for_it_from_then_on() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let page = pages.restricted;
    let (link, address) = publish(&db, &member, page).await?;
    assert_eq!(link.kept_by.user_id, member.user_id());
    db.set_page_grant(&member, page, full(&owner)).await?;

    // With the settings as they are: that is enough to take it over.
    let it = (page, link.id);
    let taken = db.change_public_link(&owner, it, &link.settings).await?;
    assert_eq!(taken.kept_by.user_id, owner.user_id());
    assert_eq!(taken.made_by, link.made_by);
    // Once more changes nothing, and is not logged.
    db.change_public_link(&owner, it, &link.settings).await?;
    db.remove_member(&owner, member.user_id()).await?;
    assert!(visitor(&db, &address).await?.is_some(), "nobody kept it");
    let expected = [
        "member-a public_link_created page_and_below",
        "owner-a public_link_changed page_and_below",
    ];
    assert_eq!(log(&test_db).await?, expected);
    test_db.close().await
}

/// Taking a link over says nothing about what it shows: that stays as it is stored, whatever the one who takes
/// it saw of it last.
#[tokio::test]
async fn whoever_takes_a_link_over_answers_for_it_and_changes_nothing_else() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let page = pages.restricted;
    let (link, address) = publish(&db, &member, page).await?;
    db.set_page_grant(&member, page, full(&owner)).await?;
    let it = (page, link.id);
    let narrowed = db.change_public_link(&member, it, &ALONE).await?;

    let taken = db.keep_public_link(&owner, it).await?;
    assert_eq!(taken.kept_by.user_id, owner.user_id());
    assert_eq!(taken.settings, ALONE);
    assert_eq!((taken.id, taken.made_by), (link.id, narrowed.made_by));
    // Once more changes nothing, and is not logged.
    db.keep_public_link(&owner, it).await?;
    db.remove_member(&owner, member.user_id()).await?;
    assert!(visitor(&db, &address).await?.is_some(), "nobody kept it");
    let expected = [
        "member-a public_link_created page_and_below",
        "member-a public_link_changed page",
        "owner-a public_link_changed page",
    ];
    assert_eq!(log(&test_db).await?, expected);
    let other = (pages.root, link.id);
    let elsewhere = db.keep_public_link(&owner, other).await;
    assert_eq!(refused_as(elsewhere), Some(ApiErrorCode::NotFound));
    test_db.close().await
}

/// A new address is for whoever makes it, and for nobody who had the one before. So the link is theirs from then
/// on, and stays when the one who kept it goes.
#[tokio::test]
async fn whoever_gives_a_link_a_new_address_answers_for_it_from_then_on() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let page = pages.restricted;
    let (link, _) = publish(&db, &member, page).await?;
    db.set_page_grant(&member, page, full(&owner)).await?;
    let (new, opens) = address(&owner, link.id);
    let renewed = db.renew_public_link(&owner, page, &new).await?;
    assert_eq!(renewed.kept_by.user_id, owner.user_id());
    db.remove_member(&owner, member.user_id()).await?;
    assert!(visitor(&db, &opens).await?.is_some(), "nobody kept it");
    test_db.close().await
}

#[tokio::test]
async fn a_new_address_takes_the_place_of_the_old_one() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let page = pages.restricted;
    let (link, old) = publish(&db, &member, page).await?;
    let inside = visitor(&db, &old).await?.context("it does not work")?;
    let (new, opens) = address(&member, link.id);
    let renewed = db.renew_public_link(&member, page, &new).await?;
    assert_eq!((renewed.id, &renewed.settings), (link.id, &link.settings));
    assert!(visitor(&db, &old).await?.is_none());
    assert_eq!(title(&db, &opens).await?, "Salaries");
    // Whoever has opened the old one reads nothing more by it, though the link is the same.
    assert!(is_no_page(db.visited_page(&inside, page).await));

    end(&db, &member, page, &link).await?;
    // There is nothing left to do, and nothing to change.
    end(&db, &member, page, &link).await?;
    end_all(&db, &member, page).await?;
    let again = address(&member, link.id).0;
    let gone = db.renew_public_link(&member, page, &again).await;
    assert_eq!(refused_as(gone), Some(ApiErrorCode::NotFound));
    test_db.close().await
}

/// Whoever may only edit a page, and somebody who cannot see it.
#[tokio::test]
async fn only_full_access_makes_changes_and_ends_a_link() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let (root, of_root) = publish(&db, &owner, pages.root).await?;
    let (restricted, of_restricted) = publish(&db, &member, pages.restricted).await?;
    for (who, page, link, code) in [
        (&member, pages.root, &root, ApiErrorCode::Forbidden),
        (
            &owner,
            pages.restricted,
            &restricted,
            ApiErrorCode::NotFound,
        ),
    ] {
        let made = db
            .create_public_link(who, page, &FOR_EVER, &new_address(who))
            .await;
        assert_eq!(refused_as(made), Some(code));
        let changed = db.change_public_link(who, (page, link.id), &FOR_EVER).await;
        assert_eq!(refused_as(changed), Some(code));
        let another = address(who, link.id).0;
        let renewed = db.renew_public_link(who, page, &another).await;
        assert_eq!(refused_as(renewed), Some(code));
        let shown = db.show_public_link_address(who, page, link.id).await;
        assert_eq!(refused_as(shown), Some(code));
        assert_eq!(refused_as(end(&db, who, page, link).await), Some(code));
        assert_eq!(refused_as(end_all(&db, who, page).await), Some(code));
    }
    assert!(visitor(&db, &of_root).await?.is_some());
    assert!(visitor(&db, &of_restricted).await?.is_some());
    test_db.close().await
}

fn into(space: ParentRef) -> MovePage {
    MovePage {
        parent: space,
        order: PageOrder::Last,
        access_change: AccessChangeConsent::Accept,
    }
}

async fn titles_below(db: &Db, address: &super::Hash) -> Result<Vec<String>> {
    let visitor = visitor(db, address).await?.context("it does not work")?;
    let below = db.visited_below(&visitor, visitor.page_id(), None).await?;
    let titles = below.pages.into_iter();
    Ok(titles.map(|page| page.title.into()).collect())
}

#[tokio::test]
async fn a_page_keeps_its_link_wherever_it_goes() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let (_, address) = publish(&db, &owner, pages.root).await?;
    assert_eq!(
        titles_below(&db, &address).await?,
        ["Budget", "Notes for Gus"]
    );
    db.move_page(&owner, pages.root, &into(pages.empty.top()))
        .await?;
    assert_eq!(title(&db, &address).await?, "Plan");
    // What is below it is what is below it then.
    db.move_page(&owner, pages.child, &into(pages.empty.top()))
        .await?;
    assert_eq!(titles_below(&db, &address).await?, ["Notes for Gus"]);
    let page_id = pages.root;
    let new = NewPage {
        parent: ParentRef::Page { page_id },
        order: PageOrder::Last,
        title: "New".to_owned().try_into()?,
        icon: None,
        markdown: None,
    };
    db.create_page(&owner, &new).await?;
    assert_eq!(titles_below(&db, &address).await?, ["Notes for Gus", "New"]);
    test_db.close().await
}

/// Whoever shares or writes on a page learns that everybody can read it, also by the link of a page above, and
/// also if they cannot open that one.
#[tokio::test]
async fn a_page_says_which_links_show_it() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let links = PublicLinks::new(&test_db, &world.a);
    let (below, alone) = (PublicReach::PageAndBelow, PublicReach::Page);
    links.publish(pages.root, &world.a.owner, below).await?;
    links.publish(pages.child, &world.a.owner, alone).await?;
    let is_public = async |scope: &Scope, page| {
        let audience = db.page_audience(scope, page).await?;
        anyhow::Ok(audience.is_public)
    };
    for (page, expected) in [
        (pages.root, true),
        (pages.child, true),
        (pages.extended, true),
        (pages.trashed, false),
    ] {
        assert_eq!(is_public(&owner, page).await?, expected);
    }
    let member = scope(&db, &world.a.member, world.a.id).await?;
    assert!(!is_public(&member, pages.restricted).await?);
    // The tree marks the same pages, for whoever reads it.
    for reader in [&owner, &member] {
        let nodes = db.tree_page(reader, None).await?.pages;
        assert!(nodes.iter().any(|node| node.is_public));
        for node in nodes {
            assert_eq!(node.is_public, is_public(reader, node.id).await?);
        }
    }
    // While the server has them turned off, no page is public.
    let without = db.clone().with_public_links(PublicLinksSwitch::Off);
    let resting = scope(&without, &world.a.owner, world.a.id).await?;
    let nodes = without.tree_page(&resting, None).await?.pages;
    assert!(nodes.iter().all(|node| !node.is_public));
    let tree = Tree::new(&test_db, &world.a);
    let page_id = pages.child;
    let deep = tree.page(ParentRef::Page { page_id }, "Deep").await?;
    // The link of the page right above it is for that page alone.
    let page = db.page_access(&owner, deep, AccessLevel::Full).await?;
    let found = db.page_public_links(&page).await?;
    assert_eq!(found.links, []);
    let named = PublicAbove::Page {
        page_id: pages.root,
        title: "Plan".to_owned().try_into()?,
    };
    assert_eq!(found.above, [named]);

    // Somebody who has full access to a page, and cannot open the one above.
    links.publish(pages.shared, &world.a.admin, below).await?;
    let page_id = pages.shared;
    let part = tree.page(ParentRef::Page { page_id }, "Part").await?;
    let page = db.page_access(&admin, part, AccessLevel::Full).await?;
    assert_eq!(db.page_public_links(&page).await?.above.len(), 1);
    test_db.close().await
}

#[tokio::test]
async fn an_admin_sees_every_link_and_names_no_page_that_they_cannot_open() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let named = |name: &str| anyhow::Ok(Some(name.to_owned().try_into()?));
    let secret = PublicLinkSettings {
        name: named("For the tax office")?,
        ..FOR_EVER
    };
    publish_as(&db, &member, pages.restricted, &secret).await?;
    let settings = PublicLinkSettings {
        name: named("For the board")?,
        shows: PublicReach::Page,
        ends_at: Some(serde_json::from_value("2126-12-25T00:00:00Z".into())?),
    };
    publish_as(&db, &admin, pages.shared, &settings).await?;
    let refused = db.public_links(&member, None).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Forbidden));

    let all = db.public_links(&admin, None).await?;
    let shown: Vec<_> = all.links.iter().map(|it| &it.page).collect();
    let minutes = PublicLinkPage::Page {
        page_id: pages.shared,
        title: "Minutes".to_owned().try_into()?,
        icon: None,
        ending: PublicLinkEnding::Allowed,
    };
    assert_eq!(shown, [&minutes, &PublicLinkPage::HiddenPage]);
    assert_eq!(all.links[0].link.settings, settings);
    // What somebody called a link says what its page is about, so it is hidden with the page.
    assert_eq!(all.links[1].link.settings, FOR_EVER);
    let maker = all.links[1].link.made_by.as_ref().context("nobody")?;
    assert_eq!(maker.user_id, member.user_id());
    let rest = db.public_links(&admin, Some(all.links[0].link.id)).await?;
    assert_eq!((rest.links.len(), rest.next), (1, None));

    // The log names the page to whoever can open it, and to whoever meant it: not to somebody who has ended a link by
    // something else.
    let subjects = async |who: &Scope| {
        let lines = db.audit(who, None).await?.entries.into_iter();
        let about = lines.filter(|line| line.action.as_str().starts_with("public_link_"));
        let about = about.map(|line| {
            let name = line.subject_name;
            format!(
                "{} {} {name:?}",
                line.action.as_str(),
                line.subject.is_some()
            )
        });
        anyhow::Ok(about.collect::<Vec<_>>())
    };
    let minutes = "public_link_created true Some(\"Minutes\")";
    let hidden = "public_link_created false None";
    assert_eq!(subjects(&admin).await?, [minutes, hidden]);
    db.set_public_links(&admin, PublicLinksSwitch::Off).await?;
    let mut lines = subjects(&admin).await?;
    let ended = lines.drain(..2).collect::<BTreeSet<_>>();
    let expected = [
        "public_link_ended false None",
        "public_link_ended true Some(\"Minutes\")",
    ];
    assert_eq!(ended, expected.map(str::to_owned).into());
    assert_eq!(lines, [minutes, hidden]);
    test_db.close().await
}

#[tokio::test]
async fn it_is_counted_how_often_a_link_is_opened() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let (link, address) = publish(&db, &member, pages.restricted).await?;
    assert_eq!((link.opened, link.last_opened_at), (0, None));
    let visitor = visitor(&db, &address).await?.context("it does not work")?;
    for _ in 0..100 {
        db.note_opened(&visitor);
    }
    let page = db
        .page_access(&member, pages.restricted, AccessLevel::Full)
        .await?;
    eventually(async || {
        let links = db.page_public_links(&page).await?.links;
        let link = links.first().context("it ended")?;
        Ok(link.opened == 100 && link.last_opened_at.is_some())
    })
    .await?;
    test_db.close().await
}

/// Whoever agrees to what an assistant does is told that everybody reads it, before and after.
#[tokio::test]
async fn whoever_approves_a_change_is_told_of_the_link() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let (a, owner) = (&world.a, scope(&db, &world.a.owner, world.a.id).await?);
    publish(&db, &owner, pages.root).await?;
    let tree = Tree::new(&test_db, a);
    let beside = tree.page(pages.team.top(), "Beside").await?;
    let program = token_scope(&test_db, &db, a, &a.owner, TokenScope::Full).await?;
    let approver = Always::new(false);
    let program = program.asking(approver.clone());
    let edit = PageEdit::SetTitle {
        title: "Money".to_owned().try_into()?,
        expected: None,
    };
    let page_id = pages.root;
    let mut refused = vec![
        db.edit_page(&program, pages.child, &edit).await.is_err(),
        db.edit_page(&program, beside, &edit).await.is_err(),
    ];
    // Nobody is asked whether a program may make a page public. It may not.
    let there = into(ParentRef::Page { page_id });
    let moved = db.move_page(&program, beside, &there).await;
    assert_eq!(refused_as(moved), Some(ApiErrorCode::WouldBePublic));
    let away = into(pages.empty.top());
    refused.push(db.move_page(&program, pages.child, &away).await.is_err());
    let keep = RestrictKeep::CurrentPeople;
    refused.push(db.restrict_page(&program, pages.child, keep).await.is_err());
    refused.push(db.trash_page(&program, pages.child).await.is_err());
    assert_eq!(refused, [true; 5]);
    let mut told = Vec::new();
    for deed in approver.asked() {
        if let Deed::Write { readers, .. } | Deed::Trash { readers, .. } = &deed {
            told.push((readers.is_public, readers.is_public));
        }
        if let Deed::Move { readers, .. } | Deed::ChangeList { readers, .. } = &deed {
            told.push((readers.before.is_public, readers.after.is_public));
        }
    }
    let (public, not) = ((true, true), (false, false));
    assert_eq!(told, [public, not, (true, false), (true, false), public]);
    test_db.close().await
}
