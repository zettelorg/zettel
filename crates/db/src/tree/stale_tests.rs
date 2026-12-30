//! What was read in one transaction changes nothing in the next, where it may be wrong.

use anyhow::Result;
use zettel_api::{
    AccessChangeConsent, AccessLevel, MovePage, PageEdit, PageOrder, PageTitle, ParentRef,
};
use zettel_test_support::fixtures::PageWorld;

use super::create::{Draft, insert};
use super::moves::relocate;
use super::order::position_in;
use super::trash::Tops;
use super::{edit, position};
use crate::DbError;
use crate::editor::EditedBy;
use crate::public::Publicity;
use crate::write::tests::{scope, world};

fn is_a_bug<T>(result: Result<T, DbError>) -> bool {
    matches!(result, Err(DbError::Internal(_)))
}

#[tokio::test]
async fn nothing_changes_by_what_another_transaction_read() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let full = AccessLevel::Full;
    let mut first = db.write_in(&owner).await?;
    let trashed = first.live_page(pages.root, full).await?;
    let moved = first.live_page(pages.root, full).await?;
    let edited = first.live_page(pages.root, full).await?;
    let ordered = first.live_page(pages.root, full).await?;
    let restored = first.page_in_trash(pages.trashed, full).await?;
    let deleted = first.page_in_trash(pages.trashed, full).await?;
    let place = first.container(pages.team.top(), full).await?;
    first.commit().await?;

    let mut tx = db.write_in(&owner).await?;
    let to = MovePage {
        parent: ParentRef::Page {
            page_id: pages.child,
        },
        order: PageOrder::Last,
        access_change: AccessChangeConsent::Accept,
    };
    let title = PageTitle::try_from("New".to_owned())?;
    let draft = Draft {
        id: zettel_api::PageId::generate(),
        position: &position::between(None, None)?,
        title: &title,
        icon: None,
    };
    assert!(is_a_bug(
        Tops::of(&mut tx, vec![trashed]).await?.trash(&mut tx).await
    ));
    assert!(is_a_bug(restored.restore(&mut tx).await));
    assert!(is_a_bug(deleted.delete(&mut tx).await));
    assert!(is_a_bug(
        relocate(&mut tx, moved, &to, Publicity::NotPublic).await
    ));
    assert!(is_a_bug(
        insert(&mut tx, &place, draft, EditedBy::Caller).await
    ));
    let last = PageOrder::Last;
    assert!(is_a_bug(position_in(&mut tx, &place, last, None).await));
    let here = tx.container(pages.team.top(), full).await?;
    let position = position_in(&mut tx, &here, last, Some(&ordered)).await;
    assert!(is_a_bug(position));
    let edit = PageEdit::SetTitle {
        title: title.clone(),
        expected: None,
    };
    assert!(is_a_bug(edit::store(&mut tx, &edited, &edit).await));
    drop(tx);
    test_db.close().await
}
