//! Who deletes what was said, and what the log keeps of it.

use anyhow::Result;
use axum::http::{Method, StatusCode};
use serde_json::Value;
use zettel_api::{ApiErrorCode, AuditAction, AuditPage, ThreadWithComments, TokenScope};

use super::{commented, thread};
use crate::tenancy::{send, send_with_token, uri};

/// The three cases of `delete_comment`: one's own, somebody else's with `edit`, and somebody else's with `full`.
/// Only the last is written to the log, with the page and without a word of the comment.
#[tokio::test]
async fn a_comment_is_deleted_by_its_author_or_with_full_access() -> Result<()> {
    let (db, people, app, pages, comments) = commented().await?;
    let a = &people.a;
    let (owner, member, guest) = (&a.owner, &a.member, &a.guest);
    let open = thread(a, pages.extended, comments.open);
    let question = format!("{open}/comments/{}", comments.question.0);
    let answer = format!("{open}/comments/{}", comments.answer.0);
    let log = async || {
        let log = send(&app, owner, Method::GET, &uri(a, "/audit"), Value::Null).await?;
        let entries = log.json::<AuditPage>()?.entries.into_iter();
        anyhow::Ok(
            entries
                .map(|it| (it.action, it.subject))
                .collect::<Vec<_>>(),
        )
    };

    // The guest may comment, and did not write the question. The member may edit, and did not write the answer.
    for (who, theirs) in [(guest, &question), (member, &answer)] {
        let refused = send(&app, who, Method::DELETE, theirs, Value::Null).await?;
        assert_eq!(refused.refused_as()?, (403, ApiErrorCode::Forbidden));
    }
    // A program that may only write deletes nothing for good: neither with its owner's full access, nor what
    // its owner wrote.
    for (who, theirs) in [(owner, &answer), (guest, &answer), (member, &question)] {
        let writing = a.api_token(&db, who, TokenScope::Write).await?;
        let refused = send_with_token(&app, &writing, Method::DELETE, theirs, Value::Null).await?;
        assert_eq!(refused.refused_as()?, (403, ApiErrorCode::Forbidden));
    }
    assert_eq!(log().await?, []);

    let own = send(&app, guest, Method::DELETE, &answer, Value::Null).await?;
    assert_eq!(own.status, StatusCode::NO_CONTENT);
    assert_eq!(
        log().await?,
        [],
        "one's own comment is nobody else's business"
    );
    let left = send(&app, guest, Method::GET, &open, Value::Null).await?;
    let left: ThreadWithComments = left.json()?;
    assert_eq!(
        left.comments.iter().map(|it| it.id).collect::<Vec<_>>(),
        [comments.question]
    );

    // The owner has full access, and takes the last comment away, and the thread with it.
    let other = send(&app, owner, Method::DELETE, &question, Value::Null).await?;
    assert_eq!(other.status, StatusCode::NO_CONTENT);
    let page = Some(pages.extended.0.to_string());
    assert_eq!(log().await?, [(AuditAction::CommentRemoved, page)]);
    for at in [&open, &question] {
        let method = if at == &open {
            Method::GET
        } else {
            Method::DELETE
        };
        let gone = send(&app, owner, method, at, Value::Null).await?;
        assert_eq!(gone.refused_as()?, (404, ApiErrorCode::NotFound));
    }
    let threads = "SELECT id::text FROM comment_threads WHERE id = $1::uuid";
    assert_eq!(
        db.texts(threads, &[&comments.open.0.to_string()]).await?,
        []
    );
    db.close().await
}

/// A whole thread goes with full access alone, and by no program with less than a `full` token.
#[tokio::test]
async fn a_thread_is_deleted_with_full_access_alone() -> Result<()> {
    let (db, people, app, pages, comments) = commented().await?;
    let a = &people.a;
    let (owner, member) = (&a.owner, &a.member);
    let open = thread(a, pages.extended, comments.open);
    // The member began it, and may edit the page.
    let refused = send(&app, member, Method::DELETE, &open, Value::Null).await?;
    assert_eq!(refused.refused_as()?, (403, ApiErrorCode::Forbidden));
    let writing = a.api_token(&db, owner, TokenScope::Write).await?;
    let refused = send_with_token(&app, &writing, Method::DELETE, &open, Value::Null).await?;
    assert_eq!(refused.refused_as()?, (403, ApiErrorCode::Forbidden));
    let full = a.api_token(&db, owner, TokenScope::Full).await?;
    let deleted = send_with_token(&app, &full, Method::DELETE, &open, Value::Null).await?;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);

    let log = send(&app, owner, Method::GET, &uri(a, "/audit"), Value::Null).await?;
    let log: AuditPage = log.json()?;
    let actions: Vec<_> = log.entries.iter().map(|it| it.action).collect();
    assert_eq!(actions, [AuditAction::ThreadRemoved]);
    let said = "SELECT id::text FROM comments WHERE thread_id = $1::uuid";
    assert_eq!(db.texts(said, &[&comments.open.0.to_string()]).await?, []);
    // The other thread of the page is as it was.
    let other = thread(a, pages.extended, comments.resolved);
    let other = send(&app, member, Method::GET, &other, Value::Null).await?;
    assert_eq!(other.json::<ThreadWithComments>()?.comments.len(), 1);
    db.close().await
}
