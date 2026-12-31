//! Who answers for a public link, and what the people of the workspace see of it.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result};
use serde_json::json;
use zettel_api::{
    AccessChangeConsent, AccessLevel, ApiErrorCode, ChangePublicLink, GrantChange, Grantee,
    NewPlace, PageDraft, PageMove, ParentRef, PartOf, PublicAbove, PublicLinkEdit,
    PublicLinkEnding, PublicLinkPage, PublicLinkSettings, PublicLinksSwitch, PublicReach, SetGrant,
};
use zettel_db::{Db, Scope};
use zettel_test_support::fixtures::{PageWorld, PublicLinks, Tree};

use super::{
    ALONE, FOR_EVER, address, end, end_all, is_no_page, log, new_address, opened, publish,
    publish_as, title, to, visitor,
};
use crate::support::{eventually, refusal, refused_as, scope, world};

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
    let taken = db
        .change_public_link(&owner, it, &to(&link.settings))
        .await?;
    assert_eq!(taken.was, None);
    assert_eq!(taken.link.kept_by.user_id, owner.user_id());
    assert_eq!(taken.link.made_by, link.made_by);
    // Once more changes nothing, and is not logged.
    db.change_public_link(&owner, it, &to(&link.settings))
        .await?;
    db.remove_member(&owner, member.user_id()).await?;
    assert!(visitor(&db, &address).await?.is_some(), "nobody kept it");
    // The line names the link and who kept it before: whoever did it keeps it now.
    let taken = format!("owner-a public_link_taken {} member-a", link.id.0);
    let expected = ["member-a public_link_created page_and_below", &taken];
    assert_eq!(log(&test_db).await?, expected);
    test_db.close().await
}

/// Two people change one link at the same time, each something else: both of it is there afterwards. And what one of them
/// would replace without having seen it is refused.
#[tokio::test]
async fn a_change_leaves_what_somebody_else_has_decided_meanwhile() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let (link, _) = publish(&db, &owner, pages.root).await?;
    let it = (pages.root, link.id);
    let edit = |body: serde_json::Value| -> Result<PublicLinkEdit> {
        let said: ChangePublicLink = serde_json::from_value(body)?;
        said.try_into()
            .map_err(|wrong| anyhow::anyhow!("{wrong:?}"))
    };
    let narrow = edit(json!({ "shows": "page", "expected_shows": "page_and_below" }))?;
    let rename = edit(json!({ "name": "Press", "expected_name": "" }))?;
    let (narrowed, renamed) = tokio::join!(
        db.change_public_link(&owner, it, &narrow),
        db.change_public_link(&owner, it, &rename),
    );
    let undo = narrowed?.was.context("nothing was there")?;
    renamed?;
    let both = async || -> Result<PublicLinkSettings> {
        let page = db
            .page_access(&owner, pages.root, AccessLevel::Full)
            .await?;
        let links = db.page_public_links(&page).await?;
        Ok(links.items[0].settings.clone())
    };
    let now = both().await?;
    assert_eq!(now.shows, PublicReach::Page);
    assert_eq!(now.name.map(String::from).as_deref(), Some("Press"));

    // Somebody whose screen still says that it has no name.
    let stale = edit(json!({ "name": "Radio", "shows": "page_and_below", "expected_name": "" }))?;
    let refused = refusal(db.change_public_link(&owner, it, &stale).await)?;
    assert_eq!(
        (refused.code, refused.field),
        (ApiErrorCode::ValueChanged, Some("name"))
    );
    assert_eq!(
        both().await?.shows,
        PublicReach::Page,
        "a half of it was stored"
    );
    // What was there can be sent back, and only once.
    let undo = PublicLinkEdit::try_from(undo).map_err(|wrong| anyhow::anyhow!("{wrong:?}"))?;
    db.change_public_link(&owner, it, &undo).await?;
    assert_eq!(both().await?.shows, PublicReach::PageAndBelow);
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
    let narrowed = db.change_public_link(&member, it, &to(&ALONE)).await?;

    let taken = db.keep_public_link(&owner, it).await?;
    assert_eq!(taken.kept_by.user_id, owner.user_id());
    assert_eq!(taken.settings, ALONE);
    assert_eq!((taken.id, taken.made_by), (link.id, narrowed.link.made_by));
    // Once more changes nothing, and is not logged.
    db.keep_public_link(&owner, it).await?;
    db.remove_member(&owner, member.user_id()).await?;
    assert!(visitor(&db, &address).await?.is_some(), "nobody kept it");
    let taken = format!("owner-a public_link_taken {} member-a", link.id.0);
    let expected = [
        "member-a public_link_created page_and_below",
        "member-a public_link_changed page",
        &taken,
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
    let taken = format!("owner-a public_link_taken {} member-a", link.id.0);
    assert!(log(&test_db).await?.contains(&taken));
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
        let changed = db
            .change_public_link(who, (page, link.id), &to(&FOR_EVER))
            .await;
        assert_eq!(refused_as(changed), Some(code));
        let another = address(who, link.id).0;
        let renewed = db.renew_public_link(who, page, &another).await;
        assert_eq!(refused_as(renewed), Some(code));
        let shown = db
            .show_public_link_address(who, page, link.id, &opened)
            .await;
        assert_eq!(refused_as(shown), Some(code));
        assert_eq!(refused_as(end(&db, who, page, link).await), Some(code));
        assert_eq!(refused_as(end_all(&db, who, page).await), Some(code));
    }
    assert!(visitor(&db, &of_root).await?.is_some());
    assert!(visitor(&db, &of_restricted).await?.is_some());
    test_db.close().await
}

fn into(space: ParentRef) -> PageMove {
    PageMove {
        place: NewPlace::last_in(space),
        access_change: AccessChangeConsent::Accept,
    }
}

async fn titles_below(db: &Db, address: &super::Hash) -> Result<Vec<String>> {
    let visitor = visitor(db, address).await?.context("it does not work")?;
    let below = db
        .visited_below(&visitor, visitor.page_id(), PartOf::default())
        .await?;
    let titles = below.items.into_iter();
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
    let new = PageDraft {
        place: NewPlace::last_in(ParentRef::Page { page_id }),
        title: "New".to_owned().try_into()?,
        icon: None,
        tags: Vec::new(),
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
        let nodes = db.tree_page(reader, PartOf::default()).await?.items;
        assert!(nodes.iter().any(|node| node.is_public));
        for node in nodes {
            assert_eq!(node.is_public, is_public(reader, node.id).await?);
        }
    }
    // While the server has them turned off, no page is public.
    let without = db.clone().with_public_links(PublicLinksSwitch::Off);
    let resting = scope(&without, &world.a.owner, world.a.id).await?;
    let nodes = without.tree_page(&resting, PartOf::default()).await?.items;
    assert!(nodes.iter().all(|node| !node.is_public));
    let tree = Tree::new(&test_db, &world.a);
    let page_id = pages.child;
    let deep = tree.page(ParentRef::Page { page_id }, "Deep").await?;
    // The link of the page right above it is for that page alone.
    let page = db.page_access(&owner, deep, AccessLevel::Full).await?;
    let found = db.page_public_links(&page).await?;
    assert_eq!(found.items, []);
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
    let refused = db.public_links(&member, PartOf::default()).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Forbidden));

    let all = db.public_links(&admin, PartOf::default()).await?;
    let shown: Vec<_> = all.items.iter().map(|it| &it.page).collect();
    let minutes = PublicLinkPage::Page {
        page_id: pages.shared,
        title: "Minutes".to_owned().try_into()?,
        icon: None,
        ending: PublicLinkEnding::Allowed,
    };
    assert_eq!(shown, [&minutes, &PublicLinkPage::HiddenPage]);
    assert_eq!(all.items[0].link.settings, settings);
    // What somebody called a link says what its page is about, so it is hidden with the page.
    assert_eq!(all.items[1].link.settings, FOR_EVER);
    let maker = all.items[1].link.made_by.as_ref().context("nobody")?;
    assert_eq!(maker.user_id, member.user_id());
    let rest = db
        .public_links(&admin, PartOf::behind(Some(all.items[0].link.id)))
        .await?;
    assert_eq!((rest.items.len(), rest.next), (1, None));

    // The log names the page to whoever can open it, and to whoever meant it: not to somebody who has ended a link by
    // something else.
    let subjects = async |who: &Scope| {
        let lines = db.audit(who, PartOf::default()).await?.items.into_iter();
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
        let links = db.page_public_links(&page).await?.items;
        let link = links.first().context("it ended")?;
        Ok(link.opened == 100 && link.last_opened_at.is_some())
    })
    .await?;
    test_db.close().await
}
