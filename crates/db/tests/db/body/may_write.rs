//! Who may change the text of a page, asked before it is changed.

use anyhow::Result;
use zettel_api::{ApiErrorCode, TokenScope};

use super::support::Server;
use crate::support::{refused_as, scope, token_scope};

#[tokio::test]
async fn it_takes_the_right_to_edit_a_page_that_is_not_in_the_trash() -> Result<()> {
    let server = Server::start().await?;
    let (db, a, pages) = (server.db(), &server.world.a, &server.pages);
    for (who, page, refused) in [
        (&a.member, pages.child, None),
        // They comment.
        (&a.guest, pages.extended, Some(ApiErrorCode::Forbidden)),
        (&a.guest, pages.child, Some(ApiErrorCode::NotFound)),
        (&a.owner, pages.restricted, Some(ApiErrorCode::NotFound)),
        (&a.owner, pages.trashed, Some(ApiErrorCode::PageTrashed)),
    ] {
        let who = scope(db, who, a.id).await?;
        assert_eq!(refused_as(db.text_to_change(&who, page).await), refused);
    }
    for (scope, refused) in [
        (TokenScope::Read, Some(ApiErrorCode::Forbidden)),
        (TokenScope::Write, None),
    ] {
        let program = token_scope(&server.test_db, db, a, &a.member, scope).await?;
        let page = db.text_to_change(&program, pages.child).await;
        assert_eq!(refused_as(page), refused);
    }
    server.close().await
}

/// The first look was a while ago: the page had to be read.
#[tokio::test]
async fn who_has_lost_the_page_meanwhile_is_refused() -> Result<()> {
    let server = Server::start().await?;
    let (db, pages) = (server.db(), &server.pages);
    let page = db.text_to_change(&server.scope, pages.child).await?;
    db.may_still_write(&page).await?;
    let owner = scope(db, &server.world.a.owner, server.world.a.id).await?;
    db.trash_page(&owner, pages.child).await?;
    let again = db.may_still_write(&page).await;
    assert_eq!(refused_as(again), Some(ApiErrorCode::PageTrashed));
    server.close().await
}
