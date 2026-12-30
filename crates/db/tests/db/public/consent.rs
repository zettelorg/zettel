//! Nothing becomes public without somebody saying so.

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessChangeConsent, AccessLevel, ApiErrorCode, MovePage, NewPage, PageId, PageOrder,
    ParentRef, PublicConsent, PublicReach, RestorePage, SubpageCopy, TokenScope,
};
use zettel_db::{Db, Scope};
use zettel_test_support::fixtures::{PageWorld, PublicLinks, Tree};

use super::{Hash, publish, visitor};
use crate::support::{copy_pages, refused_as, scope, token_scope, world};

const PUBLIC: Option<ApiErrorCode> = Some(ApiErrorCode::WouldBePublic);

fn below(page_id: PageId) -> MovePage {
    MovePage {
        parent: ParentRef::Page { page_id },
        order: PageOrder::Last,
        access_change: AccessChangeConsent::Ask,
    }
}

/// Whether the page says so.
pub(super) async fn is_public(db: &Db, who: &Scope, page: PageId) -> Result<bool> {
    let page = db.page_access(who, page, AccessLevel::View).await?;
    Ok(db.page(&page).await?.node.is_public)
}

pub(super) async fn is_shown(db: &Db, link: &Hash, page: PageId) -> Result<bool> {
    let visitor = visitor(db, link).await?.context("it does not work")?;
    Ok(db.visited_page(&visitor, page).await.is_ok())
}

/// A person says yes. Nobody else can: neither a program, nor whoever may only edit the page.
#[tokio::test]
async fn a_move_below_a_public_page_takes_full_access_and_a_yes() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let pages = PageWorld::create(&test_db, a).await?;
    let owner = scope(&db, &a.owner, a.id).await?;
    let member = scope(&db, &a.member, a.id).await?;
    let (_, link) = publish(&db, &owner, pages.root).await?;
    let tree = Tree::new(&test_db, a);
    let moved = tree.page(pages.team.top(), "Beside").await?;
    let page_id = moved;
    let inside = tree.page(ParentRef::Page { page_id }, "Inside").await?;
    let to = below(pages.root);
    let program = token_scope(&test_db, &db, a, &a.owner, TokenScope::Full).await?;

    let yes = PublicConsent::Accept;
    for (who, code) in [
        (
            member.clone().publishing(yes),
            Some(ApiErrorCode::Forbidden),
        ),
        (member, Some(ApiErrorCode::Forbidden)),
        (program.clone(), PUBLIC),
        (program.publishing(yes), PUBLIC),
        (owner.clone(), PUBLIC),
        (owner.clone().publishing(PublicConsent::Ask), PUBLIC),
    ] {
        let refused = db.move_page(&who, moved, &to).await;
        assert_eq!(refused_as(refused), code, "{who:?}");
        assert!(!is_shown(&db, &link, inside).await?);
        assert!(!is_public(&db, &owner, moved).await?);
    }
    let there = db
        .move_page(&owner.clone().publishing(yes), moved, &to)
        .await?;
    assert!(there.node.is_public);
    assert!(is_shown(&db, &link, inside).await?);
    // From one public place to another nothing changes, and nobody is asked. Nor on the way out.
    db.move_page(&owner, inside, &below(pages.child)).await?;
    let out = MovePage {
        parent: pages.team.top(),
        ..to
    };
    assert!(!db.move_page(&owner, moved, &out).await?.node.is_public);
    test_db.close().await
}

/// A link for a page alone shows nothing of what is below it, unless there is another one above.
#[tokio::test]
async fn it_is_only_asked_where_a_link_shows_what_is_below() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let pages = PageWorld::create(&test_db, a).await?;
    let owner = scope(&db, &a.owner, a.id).await?;
    let links = PublicLinks::new(&test_db, a);
    let (alone, with_below) = (PublicReach::Page, PublicReach::PageAndBelow);
    links.publish(pages.child, &a.owner, alone).await?;
    let tree = Tree::new(&test_db, a);
    let moved = tree.page(pages.team.top(), "Beside").await?;
    assert!(
        !db.move_page(&owner, moved, &below(pages.child))
            .await?
            .node
            .is_public
    );
    let out = MovePage {
        parent: pages.team.top(),
        ..below(moved)
    };
    db.move_page(&owner, moved, &out).await?;

    // The one that is moved has a link for itself. The pages in it become public all the same.
    links.publish(moved, &a.owner, alone).await?;
    links.publish(pages.root, &a.owner, with_below).await?;
    for to in [pages.root, pages.child] {
        let refused = db.move_page(&owner, moved, &below(to)).await;
        assert_eq!(refused_as(refused), PUBLIC);
    }
    // While the server has no public links as well: they are there again when it has.
    let without = db
        .clone()
        .with_public_links(zettel_api::PublicLinksSwitch::Off);
    let owner = scope(&without, &a.owner, a.id).await?;
    let refused = without.move_page(&owner, moved, &below(pages.root)).await;
    assert_eq!(refused_as(refused), PUBLIC);
    test_db.close().await
}

/// Whatever else puts a page there that somebody has written before.
#[tokio::test]
async fn the_other_ways_there_ask_as_well() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let pages = PageWorld::create(&test_db, a).await?;
    let owner = scope(&db, &a.owner, a.id).await?;
    let agreeing = owner.clone().publishing(PublicConsent::Accept);
    let tree = Tree::new(&test_db, a);
    let page_id = pages.root;
    let gone = tree.page(ParentRef::Page { page_id }, "Gone").await?;
    let elsewhere = tree.page(pages.team.top(), "Elsewhere").await?;
    for page in [gone, elsewhere] {
        db.trash_page(&owner, page).await?;
    }
    let (_, link) = publish(&db, &owner, pages.root).await?;

    // The link was made while they were in the trash.
    let to = below(pages.root);
    let into = RestorePage::Into {
        parent: to.parent,
        access_change: AccessChangeConsent::Ask,
    };
    for (page, how) in [(gone, &RestorePage::Original), (elsewhere, &into)] {
        let refused = db.restore_page(&owner, page, how).await;
        assert_eq!(refused_as(refused), PUBLIC);
        assert!(db.restore_page(&agreeing, page, how).await?.node.is_public);
        assert!(is_shown(&db, &link, page).await?);
    }

    // A page that only some can open becomes like the one above it.
    db.restrict_page(&owner, gone, zettel_api::RestrictKeep::CurrentPeople)
        .await?;
    assert!(!is_shown(&db, &link, gone).await?);
    let refused = db.inherit_page_access(&owner, gone).await;
    assert_eq!(refused_as(refused), PUBLIC);
    assert!(!is_shown(&db, &link, gone).await?);
    db.inherit_page_access(&agreeing, gone).await?;
    assert!(is_shown(&db, &link, gone).await?);
    test_db.close().await
}

/// What is new says nothing that was not said in public already.
#[tokio::test]
async fn a_new_page_and_a_copy_need_no_yes() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let pages = PageWorld::create(&test_db, a).await?;
    let member = scope(&db, &a.member, a.id).await?;
    let owner = scope(&db, &a.owner, a.id).await?;
    let (_, link) = publish(&db, &owner, pages.root).await?;
    let page_id = pages.root;
    let new = NewPage {
        parent: ParentRef::Page { page_id },
        order: PageOrder::Last,
        title: "New".to_owned().try_into()?,
        icon: None,
        markdown: None,
    };
    let new = db.create_page(&member, &new).await?.page;
    assert!(new.node.is_public);
    let copy = copy_pages(&db, &member, pages.child, SubpageCopy::All).await?;
    assert!(is_shown(&db, &link, copy.page.node.id).await?);

    // It is beside the original, where the link shows what is not restricted. Its copy stays so.
    let copy = copy_pages(&db, &member, pages.restricted, SubpageCopy::All).await?;
    assert!(!copy.page.node.is_public);
    assert!(!is_shown(&db, &link, copy.page.node.id).await?);
    test_db.close().await
}

/// Also a guest, who may write there: whoever writes for everybody has to know it.
#[tokio::test]
async fn a_public_page_says_so_to_everybody_who_can_open_it() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let pages = PageWorld::create(&test_db, a).await?;
    let owner = scope(&db, &a.owner, a.id).await?;
    let guest = scope(&db, &a.guest, a.id).await?;
    let program = token_scope(&test_db, &db, a, &a.guest, TokenScope::Read).await?;
    let says = async |who: &Scope| is_public(&db, who, pages.extended).await;
    for who in [&owner, &guest, &program] {
        assert!(!says(who).await?);
    }
    publish(&db, &owner, pages.root).await?;
    for (who, may_open) in [(&owner, true), (&guest, false), (&program, false)] {
        // They cannot open the page that has the link.
        let above = db.page_access(who, pages.root, AccessLevel::View).await;
        assert_eq!(above.is_ok(), may_open);
        assert!(says(who).await?);
    }
    db.set_public_links(&owner, zettel_api::PublicLinksSwitch::Off)
        .await?;
    assert!(!says(&guest).await?);
    test_db.close().await
}
