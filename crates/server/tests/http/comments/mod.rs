//! Comments over HTTP: a thread from its first comment to its last, and what is refused, and how. Who may call what
//! is in the sweep, and what everybody sees in `leaks`.

mod bodies;
mod deleting;

use anyhow::Result;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_api::{
    ApiErrorCode, Comment, CommentAuthor, EditedThrough, PageId, Thread, ThreadAnchor, ThreadId,
    ThreadList, ThreadStatus, ThreadWithComments, TokenScope, UserId,
};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{CommentWorld, Fixture, PageWorld, World};

use crate::support::App;
use crate::tenancy::{send, send_with_token, uri, world};

/// A workspace with pages, and comments on some.
async fn commented() -> Result<(TestDb, World, App, PageWorld, CommentWorld)> {
    let (db, people, app) = world().await?;
    let pages = PageWorld::create(&db, &people.a).await?;
    let comments = CommentWorld::create(&db, &people.a, &pages).await?;
    Ok((db, people, app, pages, comments))
}

fn threads(workspace: &Fixture, page: PageId) -> String {
    uri(workspace, &format!("/pages/{}/threads", page.0))
}

fn thread(workspace: &Fixture, page: PageId, thread: ThreadId) -> String {
    format!("{}/{}", threads(workspace, page), thread.0)
}

/// One line of plain text, as a comment is sent.
fn line(text: &str) -> Value {
    json!([{ "type": "text", "text": text, "marks": [] }])
}

fn said(text: &str) -> Value {
    json!({ "text": line(text) })
}

fn author(comment: &Comment) -> Option<UserId> {
    match &comment.by {
        CommentAuthor::Person { person, .. } => Some(person.user_id),
        CommentAuthor::Gone => None,
    }
}

#[tokio::test]
async fn a_thread_is_begun_answered_changed_and_resolved() -> Result<()> {
    let (db, people, app, pages, _) = commented().await?;
    let a = &people.a;
    let (member, guest) = (&a.member, &a.guest);
    let all = threads(a, pages.extended);
    let new = json!({ "target": { "on": "page" }, "text": line("Who brings the map?") });
    let begun = send(&app, member, Method::POST, &all, new).await?;
    assert_eq!(begun.status, StatusCode::CREATED);
    let begun: Thread = begun.json()?;
    assert_eq!(begun.anchor, ThreadAnchor::Page);
    assert_eq!(begun.status, ThreadStatus::Open);
    assert_eq!((begun.replies, &begun.last), (0, &None));
    assert_eq!(author(&begun.first), Some(member.id));

    let one = thread(a, pages.extended, begun.id);
    let answers = format!("{one}/comments");
    let answer = send(&app, guest, Method::POST, &answers, said("I do.")).await?;
    assert_eq!(answer.status, StatusCode::CREATED);
    let answer: Comment = answer.json()?;
    assert_eq!(answer.edited_at, None);

    // Only whoever wrote it changes it, whatever they may do with the page.
    let of_guest = format!("{answers}/{}", answer.id.0);
    for other in [member, &a.owner] {
        let refused = send(&app, other, Method::PUT, &of_guest, said("I do not.")).await?;
        assert_eq!(refused.refused_as()?, (403, ApiErrorCode::Forbidden));
    }
    let changed = send(
        &app,
        guest,
        Method::PUT,
        &of_guest,
        said("I do, on Friday."),
    )
    .await?;
    let changed: Comment = changed.json()?;
    assert!(changed.edited_at.is_some());
    assert_eq!(
        serde_json::to_value(&changed.said)?["text"],
        line("I do, on Friday.")
    );
    // The same words once more are no change.
    let same = send(
        &app,
        guest,
        Method::PUT,
        &of_guest,
        said("I do, on Friday."),
    )
    .await?;
    assert_eq!(same.json::<Comment>()?, changed);

    let whole = send(&app, guest, Method::GET, &one, Value::Null).await?;
    let whole: ThreadWithComments = whole.json()?;
    assert_eq!(whole.comments, [begun.first.clone(), changed.clone()]);
    assert_eq!(
        (whole.thread.replies, whole.thread.last),
        (1, Some(changed))
    );

    // Anybody who may comment resolves any thread, and opens it again.
    let state = format!("{one}/state");
    let resolved = send(
        &app,
        guest,
        Method::PUT,
        &state,
        json!({ "state": "resolved" }),
    )
    .await?;
    let resolved: Thread = resolved.json()?;
    let ThreadStatus::Resolved { by, .. } = &resolved.status else {
        anyhow::bail!("{resolved:?}");
    };
    assert_eq!(by.as_ref().map(|it| it.user_id), Some(guest.id));
    let late = send(
        &app,
        member,
        Method::POST,
        &answers,
        said("And the compass?"),
    )
    .await?;
    assert_eq!(late.refused_as()?, (409, ApiErrorCode::Conflict));
    for (wanted, listed) in [("open", false), ("resolved", true)] {
        let part = send(
            &app,
            member,
            Method::GET,
            &format!("{all}?state={wanted}"),
            Value::Null,
        )
        .await?;
        let part: ThreadList = part.json()?;
        let is_listed = part.threads.iter().any(|it| it.id == begun.id);
        assert_eq!(is_listed, listed, "{wanted}");
    }
    let open = send(
        &app,
        member,
        Method::PUT,
        &state,
        json!({ "state": "open" }),
    )
    .await?;
    assert_eq!(open.json::<Thread>()?.status, ThreadStatus::Open);
    let late = send(
        &app,
        member,
        Method::POST,
        &answers,
        said("And the compass?"),
    )
    .await?;
    assert_eq!(late.status, StatusCode::CREATED);
    db.close().await
}

/// A list without `state` is of the open threads, oldest first, and `after` goes on behind one of them.
#[tokio::test]
async fn the_threads_of_a_page_are_listed_in_parts() -> Result<()> {
    let (db, people, app, pages, comments) = commented().await?;
    let a = &people.a;
    let all = threads(a, pages.extended);
    let new = json!({ "target": { "on": "page" }, "text": line("Who brings the map?") });
    let second: Thread = send(&app, &a.member, Method::POST, &all, new)
        .await?
        .json()?;
    let first = send(&app, &a.guest, Method::GET, &all, Value::Null).await?;
    let first: ThreadList = first.json()?;
    let ids: Vec<_> = first.threads.iter().map(|it| it.id).collect();
    assert_eq!(ids, [comments.open, second.id]);
    assert_eq!(first.next, None);
    assert_eq!(first.threads[0].replies, 1);
    let rest = format!("{all}?after={}", comments.open.0);
    let rest: ThreadList = send(&app, &a.guest, Method::GET, &rest, Value::Null)
        .await?
        .json()?;
    assert_eq!(rest.threads, [second]);
    db.close().await
}

/// The words of a refusal, and the part of the request that they are about.
#[tokio::test]
async fn what_is_wrong_with_a_comment_is_named() -> Result<()> {
    let (db, people, app, pages, comments) = commented().await?;
    let a = &people.a;
    let all = threads(a, pages.extended);
    let long = "x".repeat(2001);
    let coloured =
        json!([{ "type": "text", "text": "Red", "marks": [{ "type": "color", "color": "red" }] }]);
    for (body, field) in [
        // Comments on some words of a page are not there yet.
        (
            json!({ "target": { "on": "text" }, "text": line("Why?") }),
            "target",
        ),
        (json!({ "text": line("Why?") }), "target"),
        (json!({ "target": { "on": "page" }, "text": [] }), "text"),
        (
            json!({ "target": { "on": "page" }, "text": line("  ") }),
            "text",
        ),
        (
            json!({ "target": { "on": "page" }, "text": line(&long) }),
            "text",
        ),
        (
            json!({ "target": { "on": "page" }, "text": coloured }),
            "text",
        ),
    ] {
        let wrong = send(&app, &a.member, Method::POST, &all, body.clone()).await?;
        assert_eq!(
            wrong.refused_as()?,
            (400, ApiErrorCode::BadRequest),
            "{body}"
        );
        let error = wrong.error()?;
        let named = error
            .field
            .as_deref()
            .is_some_and(|it| it.starts_with(field))
            || error.message.contains(field);
        assert!(named, "{field}: {error:?}");
    }
    let open = thread(a, pages.extended, comments.open);
    let empty = send(
        &app,
        &a.member,
        Method::POST,
        &format!("{open}/comments"),
        json!({ "text": [] }),
    )
    .await?;
    assert_eq!(empty.refused_as()?, (400, ApiErrorCode::BadRequest));
    let wrong = send(
        &app,
        &a.member,
        Method::PUT,
        &format!("{open}/state"),
        json!({ "state": "closed" }),
    )
    .await?;
    assert_eq!(wrong.refused_as()?, (400, ApiErrorCode::BadRequest));
    let wrong = send(
        &app,
        &a.member,
        Method::GET,
        &format!("{all}?state=closed"),
        Value::Null,
    )
    .await?;
    assert_eq!(wrong.refused_as()?, (400, ApiErrorCode::BadRequest));
    db.close().await
}

/// A thread is of its page and a comment of its thread: named with another, neither is there.
#[tokio::test]
async fn a_thread_is_found_on_its_page_alone() -> Result<()> {
    let (db, people, app, pages, comments) = commented().await?;
    let a = &people.a;
    let member = &a.member;
    let nowhere = thread(a, pages.extended, ThreadId::generate());
    let unknown = send(&app, member, Method::GET, &nowhere, Value::Null).await?;
    assert_eq!(unknown.refused_as()?, (404, ApiErrorCode::NotFound));
    // The thread is on a page that the member alone can open. Named on this one, it is on no page: for the owner,
    // who cannot open that one, as for the member, who can.
    let elsewhere = thread(a, pages.extended, comments.secret);
    let resolved = thread(a, pages.extended, comments.resolved);
    let other = format!("{resolved}/comments/{}", comments.answer.0);
    for (method, at, body) in [
        (Method::GET, elsewhere.clone(), Value::Null),
        (Method::DELETE, elsewhere.clone(), Value::Null),
        (
            Method::PUT,
            format!("{elsewhere}/state"),
            json!({ "state": "resolved" }),
        ),
        (Method::POST, format!("{elsewhere}/comments"), said("Why?")),
    ] {
        let by_owner = send(&app, &a.owner, method.clone(), &at, body.clone()).await?;
        assert_eq!(
            by_owner.refused_as()?,
            (404, ApiErrorCode::NotFound),
            "{method} {at}"
        );
        assert_eq!(by_owner.error()?.message, unknown.error()?.message);
        // The member may not delete any thread here, and is told that before anything about this one.
        let by_member = send(&app, member, method.clone(), &at, body).await?;
        let expected = if method == Method::DELETE { 403 } else { 404 };
        assert_eq!(by_member.status.as_u16(), expected, "{method} {at}");
    }
    // The comment is the guest's own, in another thread of the same page.
    for method in [Method::PUT, Method::DELETE] {
        let body = if method == Method::PUT {
            said("Why?")
        } else {
            Value::Null
        };
        let answer = send(&app, &a.guest, method, &other, body).await?;
        assert_eq!(answer.refused_as()?, (404, ApiErrorCode::NotFound));
    }
    db.close().await
}

/// A role in the workspace opens no page, and so no comment on it.
#[tokio::test]
async fn whoever_cannot_open_a_page_learns_nothing_of_its_comments() -> Result<()> {
    let (db, people, app, pages, comments) = commented().await?;
    let a = &people.a;
    let hidden = threads(a, pages.restricted);
    let none = threads(a, PageId::generate());
    let new = json!({ "target": { "on": "page" }, "text": line("Why?") });
    let secret = format!("/{}", comments.secret.0);
    let comment = format!("{secret}/comments/{}", comments.secret_comment.0);
    for who in [&a.owner, &a.admin, &a.guest] {
        for (method, rest, body) in [
            (Method::GET, "", Value::Null),
            (Method::POST, "", new.clone()),
            (Method::GET, secret.as_str(), Value::Null),
            (Method::DELETE, secret.as_str(), Value::Null),
            (Method::PUT, comment.as_str(), said("Why?")),
            (Method::DELETE, comment.as_str(), Value::Null),
        ] {
            let at = |page: &str| format!("{page}{rest}");
            let answer = send(&app, who, method.clone(), &at(&hidden), body.clone()).await?;
            let unknown = send(&app, who, method.clone(), &at(&none), body).await?;
            assert_eq!(
                answer.refused_as()?,
                (404, ApiErrorCode::NotFound),
                "{method} {rest}"
            );
            assert_eq!(answer.body, unknown.body, "{method} {rest}");
        }
    }
    let read = send(
        &app,
        &a.member,
        Method::GET,
        &format!("{hidden}{secret}"),
        Value::Null,
    )
    .await?;
    let read: ThreadWithComments = read.json()?;
    assert_eq!(
        serde_json::to_value(&read.comments[0].said)?["text"],
        line(CommentWorld::SECRET)
    );
    db.close().await
}

/// What was said is still read there, and nothing is added to it.
#[tokio::test]
async fn a_page_in_the_trash_shows_its_comments_and_takes_none() -> Result<()> {
    let (db, people, app, pages, comments) = commented().await?;
    let a = &people.a;
    let all = threads(a, pages.trashed);
    let listed: ThreadList = send(&app, &a.owner, Method::GET, &all, Value::Null)
        .await?
        .json()?;
    assert_eq!(
        listed.threads.iter().map(|it| it.id).collect::<Vec<_>>(),
        [comments.old]
    );
    let old = thread(a, pages.trashed, comments.old);
    let new = json!({ "target": { "on": "page" }, "text": line("Why?") });
    for (method, at, body) in [
        (Method::POST, all.clone(), new),
        (Method::POST, format!("{old}/comments"), said("Why?")),
        (
            Method::PUT,
            format!("{old}/state"),
            json!({ "state": "resolved" }),
        ),
        (Method::DELETE, old.clone(), Value::Null),
        (
            Method::DELETE,
            format!("{old}/comments/{}", comments.old_comment.0),
            Value::Null,
        ),
    ] {
        let answer = send(&app, &a.owner, method.clone(), &at, body).await?;
        assert_eq!(
            answer.refused_as()?,
            (409, ApiErrorCode::PageTrashed),
            "{method} {at}"
        );
    }
    db.close().await
}

/// A comment says which program wrote it, by the name of its token, to whoever may edit the page.
#[tokio::test]
async fn a_comment_by_a_program_says_so() -> Result<()> {
    let (db, people, app, pages, comments) = commented().await?;
    let a = &people.a;
    let token = a.api_token(&db, &a.member, TokenScope::Write).await?;
    let open = thread(a, pages.extended, comments.open);
    let answers = format!("{open}/comments");
    let written =
        send_with_token(&app, &token, Method::POST, &answers, said("By a script.")).await?;
    assert_eq!(written.status, StatusCode::CREATED);
    let written: Comment = written.json()?;
    let CommentAuthor::Person { person, through } = &written.by else {
        anyhow::bail!("{written:?}");
    };
    assert_eq!(person.user_id, a.member.id);
    assert!(
        matches!(through, Some(EditedThrough::Rest { token: Some(_) })),
        "{through:?}"
    );
    // The guest may only comment there, and is not told what the token is called.
    let whole = send(&app, &a.guest, Method::GET, &open, Value::Null).await?;
    let whole: ThreadWithComments = whole.json()?;
    let last = whole.comments.last().map(|it| &it.by);
    let Some(CommentAuthor::Person { through, .. }) = last else {
        anyhow::bail!("{last:?}");
    };
    assert_eq!(through, &Some(EditedThrough::Rest { token: None }));
    // A token that only reads reads them, and writes nothing.
    let reading = a.api_token(&db, &a.member, TokenScope::Read).await?;
    let read = send_with_token(&app, &reading, Method::GET, &open, Value::Null).await?;
    assert_eq!(read.status, StatusCode::OK);
    let refused = send_with_token(&app, &reading, Method::POST, &answers, said("Why?")).await?;
    assert_eq!(refused.refused_as()?, (403, ApiErrorCode::Forbidden));
    db.close().await
}
