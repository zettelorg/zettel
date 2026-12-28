//! Who may change the text of a page, asked before it is changed.

use anyhow::{Context as _, Result};
use zettel_api::{ApiErrorCode, TokenScope};
use zettel_db::approval::{Deed, Readers};
use zettel_db::body::{Beginning, TextChange};
use zettel_db::{Intent, Refusal};
use zettel_doc::blocks::Extent;

use super::support::Server;
use crate::approver::Always;
use crate::support::{refusal, refused_as, scope, token_scope};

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
    let member = server.scope.clone();
    let with_line = member.clone().asking(Always::new(true));
    for scope in [member, with_line] {
        let page = db.text_to_change(&scope, pages.child).await?;
        db.agree_to_text(&page, TextChange::Append).await?;
        let owner = crate::support::scope(db, &server.world.a.owner, server.world.a.id).await?;
        db.trash_page(&owner, pages.child).await?;
        let agreed = db.agree_to_text(&page, TextChange::Append).await;
        assert_eq!(refused_as(agreed), Some(ApiErrorCode::PageTrashed));
        db.restore_page(&owner, pages.child, &zettel_api::RestorePage::Original)
            .await?;
    }
    server.close().await
}

#[tokio::test]
async fn a_program_is_asked_what_it_does_and_nothing_is_done_yet() -> Result<()> {
    let server = Server::start().await?;
    let (db, a, child) = (server.db(), &server.world.a, server.pages.child);
    server
        .test_db
        .run("DELETE FROM token_activity", &[])
        .await?;
    let extent = Extent {
        blocks: 120,
        changed: 1,
        letters_gone: 7,
        ..Extent::default()
    };
    let since = serde_json::from_value("2026-12-25T15:04:05Z".into())?;
    for (change, agrees) in [
        (TextChange::Append, true),
        (TextChange::Rewrite(extent), true),
        (TextChange::Rewrite(extent), false),
        (TextChange::BeginAgain(Beginning::AsItWas(since)), true),
    ] {
        let program = token_scope(&server.test_db, db, a, &a.member, TokenScope::Write).await?;
        let program = db.begin_activity(program, "write_page", None, Intent::ToChange);
        let approver = Always::new(agrees);
        let program = program.await?.asking(approver.clone());
        let page = db.text_to_change(&program, child).await?;
        let agreed = db.agree_to_text(&page, change).await;
        if agrees {
            agreed?;
        } else {
            assert_eq!(refusal(agreed)?, Refusal::NOT_APPROVED);
        }
        let deed = approver.asked().pop().context("nobody was asked")?;
        let everybody = Readers {
            people: 4,
            guests: 0,
            is_public: false,
        };
        let (place, readers) = match (deed, change) {
            (Deed::Write { to, readers }, TextChange::Append) => (to, readers),
            (
                Deed::Rewrite {
                    page,
                    extent: told,
                    readers,
                },
                TextChange::Rewrite(extent),
            ) if told == extent => (page, readers),
            (
                Deed::Recover {
                    page,
                    with,
                    readers,
                },
                TextChange::BeginAgain(from),
            ) if with == from => (page, readers),
            (other, _) => anyhow::bail!("{change:?} is told as {other:?}"),
        };
        let titles: Vec<_> = place.titles.iter().map(|it| it.name.as_str()).collect();
        assert_eq!((titles, readers), (vec!["Plan", "Budget"], everybody));
        // The change comes after this, and may still fail.
        let lines = "SELECT coalesce(outcome, 'open') FROM token_activity ORDER BY id DESC LIMIT 1";
        let line = server.test_db.texts(lines, &[]).await?;
        assert_eq!(line, [Some("open".to_owned())]);
    }
    server.close().await
}
