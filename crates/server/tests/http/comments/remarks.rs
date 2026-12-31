//! Commenting in one call, in Markdown, and what a reader gets of that.

use anyhow::{Context as _, Result};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_api::{
    AddedComment, ApiErrorCode, ChangedComment, CommentSaid, NotificationList, ThreadList,
    ThreadWithComments,
};

use super::{commented, thread, threads};
use crate::tenancy::{send, uri};

fn markdown(said: &CommentSaid) -> Result<&str> {
    match said {
        CommentSaid::Text { markdown, .. } => Ok(markdown),
        CommentSaid::Unreadable => anyhow::bail!("it cannot be read"),
    }
}

/// With names, which each reader sees as they may: the guest cannot open the page that is linked.
#[tokio::test]
async fn a_comment_in_markdown_is_told_and_read_as_markdown() -> Result<()> {
    let (db, people, app, pages, _) = commented().await?;
    let a = &people.a;
    let page = pages.extended;
    let at = uri(a, &format!("/pages/{}/comments", page.0));
    let says = format!(
        "[@Gus](zettel:user/{}), see **this**: [Budget](zettel:page/{})\n\nThanks",
        a.guest.id.0, pages.child.0
    );
    let body = json!({ "markdown": says });
    let made = send(&app, &a.member, Method::POST, &at, body).await?;
    assert_eq!(made.status, StatusCode::CREATED);
    let made: AddedComment = made.json()?;
    let read = markdown(&made.comment.said)?.to_owned();
    // Who and what it names is called what it is called, and the end of a paragraph is the end of a line. Other words on a
    // mention are the author's own, and stay beside it.
    let guest = a.guest.email.split_once('@').context("no name")?.0;
    let mentioned = format!("[@{guest}](zettel:user/{}) @Gus, see ", a.guest.id.0);
    assert!(read.starts_with(&mentioned), "{read}");
    assert!(read.contains("[Budget](zettel:page/"), "{read}");
    assert!(read.ends_with("\\\nThanks"), "{read}");
    let inbox = uri(a, "/notifications");
    let inbox = send(&app, &a.guest, Method::GET, &inbox, Value::Null).await?;
    assert_eq!(inbox.json::<NotificationList>()?.items.len(), 1);

    let all = threads(a, page);
    let shown = send(&app, &a.guest, Method::GET, &all, Value::Null).await?;
    let shown: ThreadList = shown.json()?;
    let mine = shown.items.iter().find(|it| it.id == made.thread_id);
    let mine = markdown(&mine.context("it is not there")?.first.said)?;
    assert!(mine.contains("**this**"), "{mine}");
    assert!(!mine.contains("Budget"), "{mine}");

    // What was read is sent back as it is, and changes nothing.
    let one = format!(
        "{}/comments/{}",
        thread(a, page, made.thread_id),
        made.comment.id.0
    );
    let same = json!({ "markdown": read });
    let same = send(&app, &a.member, Method::PUT, &one, same).await?;
    let same: ChangedComment = same.json()?;
    assert_eq!(same.comment, made.comment);
    let other = send(
        &app,
        &a.member,
        Method::PUT,
        &one,
        json!({ "markdown": "No." }),
    )
    .await?;
    let other: ChangedComment = other.json()?;
    assert_eq!(markdown(&other.comment.said)?, "No.");
    assert_eq!(other.was, made.comment.said);
    // So it can be put back.
    let back = json!({ "markdown": markdown(&other.was)? });
    let back = send(&app, &a.member, Method::PUT, &one, back).await?;
    assert_eq!(
        back.json::<ChangedComment>()?.comment.said,
        made.comment.said
    );

    // The page and the guest get other names after it was read. The older ones could be words of its author.
    let page_now = "UPDATE pages SET title = 'Costs' WHERE id = $1::uuid";
    let guest_now = "UPDATE users SET display_name = 'Augusta' WHERE id = $1::uuid";
    for (sql, id) in [(page_now, pages.child.0), (guest_now, a.guest.id.0)] {
        assert_eq!(db.run(sql, &[&id.to_string()]).await?, 1);
    }
    let soon = read.replace("Thanks", "Soon");
    let older = json!({ "markdown": soon });
    let older = send(&app, &a.member, Method::PUT, &one, older).await?;
    assert_eq!(older.status, StatusCode::BAD_REQUEST);
    let older = older.error()?;
    assert_eq!(older.field.as_deref(), Some("markdown"));
    let today = format!("[@Augusta](zettel:user/{})", a.guest.id.0);
    assert!(older.message.contains(&today), "{older:?}");
    let named = soon.replace(&format!("[@{guest}]"), "[@Augusta]");
    let words =
        json!({ "markdown": format!("{named}, not [the old one](zettel:page/{})", pages.child.0) });
    let words = send(&app, &a.member, Method::PUT, &one, words).await?;
    assert_eq!(words.status, StatusCode::BAD_REQUEST);
    assert!(words.error()?.message.contains("\"Budget\""));
    let later = json!({ "markdown": named.replace("[Budget]", "[Costs]") });
    let later = send(&app, &a.member, Method::PUT, &one, later).await?;
    let later: ChangedComment = later.json()?;
    let says = markdown(&later.comment.said)?;
    let mentioned = format!("[@Augusta](zettel:user/{}) @Gus, see ", a.guest.id.0);
    assert!(says.starts_with(&mentioned), "{says}");
    let linked = format!("[Costs](zettel:page/{})", pages.child.0);
    assert!(says.contains(&linked), "{says}");
    assert!(!says.contains("Budget") && says.ends_with("Soon"), "{says}");
    // Nobody else may change it, and nothing of it is told by trying.
    let theirs = json!({ "markdown": read });
    let refused = send(&app, &a.guest, Method::PUT, &one, theirs).await?;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    db.close().await
}

/// Whoever wrote a comment is told first that its page is in the trash, and not to correct a name for nothing.
#[tokio::test]
async fn on_a_page_in_the_trash_nobody_is_told_to_correct_a_name() -> Result<()> {
    let (db, people, app, pages, _) = commented().await?;
    let a = &people.a;
    let page = uri(a, &format!("/pages/{}", pages.extended.0));
    let link =
        |words: &str| json!({ "markdown": format!("[{words}](zettel:page/{})", pages.child.0) });
    let at = format!("{page}/comments");
    let made = send(&app, &a.member, Method::POST, &at, link("")).await?;
    let made: AddedComment = made.json()?;
    let one = format!(
        "{}/comments/{}",
        thread(a, pages.extended, made.thread_id),
        made.comment.id.0
    );
    let older = send(&app, &a.member, Method::PUT, &one, link("Older")).await?;
    assert_eq!(older.refused_as()?, (400, ApiErrorCode::BadRequest));
    let trash = format!("{page}/trash");
    let trashed = send(&app, &a.owner, Method::POST, &trash, Value::Null).await?;
    assert!(trashed.status.is_success(), "{}", trashed.status);
    let older = send(&app, &a.member, Method::PUT, &one, link("Older")).await?;
    assert_eq!(older.refused_as()?, (409, ApiErrorCode::PageTrashed));
    db.close().await
}

#[tokio::test]
async fn one_call_answers_in_a_thread() -> Result<()> {
    let (db, people, app, pages, comments) = commented().await?;
    let a = &people.a;
    let at = uri(a, &format!("/pages/{}/comments", pages.extended.0));
    let answer = json!({ "thread_id": comments.open, "markdown": "On Friday." });
    let made = send(&app, &a.guest, Method::POST, &at, answer).await?;
    let made: AddedComment = made.json()?;
    assert_eq!(made.thread_id, comments.open);
    let one = thread(a, pages.extended, comments.open);
    let whole = send(&app, &a.guest, Method::GET, &one, Value::Null).await?;
    let whole: ThreadWithComments = whole.json()?;
    assert_eq!(whole.items.last(), Some(&made.comment));
    // A thread of another page is none of this one.
    let elsewhere = json!({ "thread_id": comments.secret, "markdown": "Hm." });
    let refused = send(&app, &a.member, Method::POST, &at, elsewhere).await?;
    assert_eq!(refused.status, StatusCode::NOT_FOUND);
    db.close().await
}
