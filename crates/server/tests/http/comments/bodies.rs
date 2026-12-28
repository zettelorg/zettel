//! What a comment may say, how much of a thread one answer has, and what becomes of a comment that cannot be read.

use anyhow::{Context as _, Result};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, CommentId, PageId, ThreadId, WIRE_LIMITS};
use zettel_test_support::fixtures::{Actor, Comments, Fixture, words};

use super::{commented, line, thread, threads};
use crate::support::App;
use crate::tenancy::send;

/// The three ways that the text of a comment comes in: with a new thread, as an answer, and in place of what a
/// comment of one's own said.
struct Ways {
    all: String,
    answers: String,
    own: String,
}

impl Ways {
    /// On a thread that `by` begins on `page`.
    async fn open(app: &App, a: &Fixture, by: &Actor, page: PageId) -> Result<Self> {
        let all = threads(a, page);
        let new = json!({ "target": { "on": "page" }, "text": line("Who brings the map?") });
        let begun: Value = send(app, by, Method::POST, &all, new).await?.json()?;
        let id = |value: &Value| value.as_str().map(str::to_owned).context("no id");
        let answers = format!("{all}/{}/comments", id(&begun["id"])?);
        let own = format!("{answers}/{}", id(&begun["first"]["id"])?);
        Ok(Self { all, answers, own })
    }

    fn each(&self, text: &Value) -> [(Method, &str, Value); 3] {
        [
            (
                Method::POST,
                self.all.as_str(),
                json!({ "target": { "on": "page" }, "text": text }),
            ),
            (Method::POST, self.answers.as_str(), json!({ "text": text })),
            (Method::PUT, self.own.as_str(), json!({ "text": text })),
        ]
    }
}

/// A text is cut where it has a line feed, and each line break is a piece. What comes of that is counted where
/// the text is read, so no text gets as far as the database and is refused there.
#[tokio::test]
async fn a_comment_of_many_lines_is_taken_or_refused_by_name() -> Result<()> {
    let (db, people, app, pages, _) = commented().await?;
    let a = &people.a;
    let ways = Ways::open(&app, a, &a.member, pages.extended).await?;
    // 99 lines and their ends are 198 pieces.
    for (method, at, body) in ways.each(&line(&"line\n".repeat(99))) {
        let taken = send(&app, &a.member, method.clone(), at, body).await?;
        assert!(taken.status.is_success(), "{method} {at}: {}", taken.status);
    }
    // 505 characters, and 202 pieces.
    let mut wrong = Vec::new();
    for (method, at, body) in ways.each(&line(&"line\n".repeat(101))) {
        let refused = send(&app, &a.member, method.clone(), at, body).await?;
        let field = refused.error().ok().and_then(|error| error.field);
        let is_named = field.is_some_and(|field| field.starts_with("text"));
        if refused.status != StatusCode::BAD_REQUEST || !is_named {
            let said = String::from_utf8_lossy(&refused.body);
            wrong.push(format!(
                "{method} {}: {} {said}",
                &at[at.len() - 9..],
                refused.status
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    db.close().await
}

/// The addresses of links are counted with everything else that is stored of a comment.
#[tokio::test]
async fn a_comment_is_limited_by_all_that_is_stored_of_it() -> Result<()> {
    let (db, people, app, pages, _) = commented().await?;
    let a = &people.a;
    let ways = Ways::open(&app, a, &a.member, pages.extended).await?;
    let linked = |links: usize| {
        let piece = |n: usize| {
            let href = format!("https://example.org/{n}/{}", "x".repeat(2_000));
            json!({ "type": "text", "text": "a", "marks": [{ "type": "link", "href": href }] })
        };
        Value::Array((0..links).map(piece).collect())
    };
    let small = linked(7);
    assert!(small.to_string().len() < WIRE_LIMITS.comment_bytes);
    for (method, at, body) in ways.each(&small) {
        let taken = send(&app, &a.member, method.clone(), at, body).await?;
        assert!(taken.status.is_success(), "{method} {at}: {}", taken.status);
    }
    // Nine letters of text.
    let large = linked(9);
    assert!(large.to_string().len() > WIRE_LIMITS.comment_bytes);
    for (method, at, body) in ways.each(&large) {
        let refused = send(&app, &a.member, method.clone(), at, body).await?;
        assert_eq!(
            refused.refused_as()?,
            (400, ApiErrorCode::BadRequest),
            "{method} {at}"
        );
        let error = refused.error()?;
        let field = error.field.as_deref().unwrap_or_default();
        assert!(field.starts_with("text"), "{method} {at}: {error:?}");
    }
    db.close().await
}

fn ids(comments: &Value) -> Result<Vec<String>> {
    let comments = comments.as_array().context("no list")?;
    let ids = comments.iter().map(|it| it["id"].as_str());
    let ids: Option<Vec<_>> = ids.map(|id| id.map(str::to_owned)).collect();
    ids.context("a comment without an id")
}

/// A thread with the most comments that it can have is read in parts, each with the thread itself.
#[tokio::test]
async fn the_comments_of_a_thread_come_in_parts() -> Result<()> {
    let (db, people, app, pages, _) = commented().await?;
    let a = &people.a;
    let fixture = Comments::new(&db, a);
    let page = pages.extended;
    let (id, first) = fixture.thread(page, &a.member, &words("One")).await?;
    let mut all = vec![first.0.to_string()];
    for number in 2..=WIRE_LIMITS.thread_comments {
        let said = words(&format!("Comment {number}"));
        let answer = fixture.answer((page, id), &a.guest, &said).await?;
        all.push(answer.0.to_string());
    }
    let one = thread(a, page, id);
    let mut read = Vec::new();
    let mut at = one.clone();
    let mut parts = 0;
    loop {
        let part = send(&app, &a.guest, Method::GET, &at, Value::Null).await?;
        assert_eq!(part.status, StatusCode::OK);
        let part: Value = part.json()?;
        let comments = ids(&part["comments"])?;
        assert!(
            !comments.is_empty() && comments.len() <= 50,
            "{}",
            comments.len()
        );
        // Each part says what the thread is and how long.
        assert_eq!(part["thread"]["replies"], json!(all.len() - 1));
        assert_eq!(part["thread"]["first"]["id"], json!(all[0]));
        assert_eq!(part["thread"]["last"]["id"], json!(all[all.len() - 1]));
        read.extend(comments);
        parts += 1;
        match part["next"].as_str() {
            Some(next) => {
                assert_eq!(read.last().map(String::as_str), Some(next));
                at = format!("{one}?after={next}");
            }
            None => break,
        }
    }
    assert_eq!(read, all, "each comment once, oldest first");
    assert_eq!(parts, 2);
    // Behind the last one there is nothing, and that is no fault.
    let behind = format!("{one}?after={}", all[all.len() - 1]);
    let behind: Value = send(&app, &a.guest, Method::GET, &behind, Value::Null)
        .await?
        .json()?;
    assert_eq!(
        (&behind["comments"], &behind["next"]),
        (&json!([]), &Value::Null)
    );
    db.close().await
}

/// What is stored of a comment can be damaged. Then that comment says so, and everything else is read as before.
/// Whoever wrote it puts other words in its place, and whoever has full access deletes it.
#[tokio::test]
async fn a_comment_that_cannot_be_read_says_so_and_can_go() -> Result<()> {
    let (db, people, app, pages, comments) = commented().await?;
    let a = &people.a;
    let page = pages.extended;
    let spoil = async |comment: CommentId, body: &str| {
        let sql = "UPDATE comments SET body = $2::jsonb WHERE id = $1::uuid";
        db.run(sql, &[&comment.0.to_string(), body]).await
    };
    let coloured = r#"[{"type":"text","text":"Red","marks":[{"type":"color","text":"rose","background":null}]}]"#;
    let all = threads(a, page);
    let one = |id: ThreadId| thread(a, page, id);
    for body in [
        coloured,
        "null",
        "[]",
        r#"{"type":"text"}"#,
        r#"[{"type":"video"}]"#,
    ] {
        assert_eq!(spoil(comments.answer, body).await?, 1);
        let listed = send(&app, &a.guest, Method::GET, &all, Value::Null).await?;
        assert_eq!(listed.status, StatusCode::OK, "{body}");
        let listed: Value = listed.json()?;
        let open = &listed["threads"][0];
        assert_eq!(open["first"]["said"]["kind"], json!("text"), "{body}");
        assert_eq!(
            open["last"]["said"],
            json!({ "kind": "unreadable" }),
            "{body}"
        );
        let whole = send(
            &app,
            &a.guest,
            Method::GET,
            &one(comments.open),
            Value::Null,
        )
        .await?;
        assert_eq!(whole.status, StatusCode::OK, "{body}");
        let whole: Value = whole.json()?;
        let damaged = &whole["comments"][1];
        assert_eq!(damaged["said"], json!({ "kind": "unreadable" }), "{body}");
        // Who wrote it and when is sound, and is told.
        assert_eq!(damaged["id"], json!(comments.answer.0.to_string()));
        assert_eq!(
            damaged["by"]["person"]["user_id"],
            json!(a.guest.id.0.to_string())
        );
        assert!(damaged["created_at"].is_string(), "{damaged}");
    }
    // Its author says it again.
    let answer = format!("{}/comments/{}", one(comments.open), comments.answer.0);
    let again = json!({ "text": line("Since Tuesday.") });
    let healed = send(&app, &a.guest, Method::PUT, &answer, again).await?;
    assert_eq!(healed.status, StatusCode::OK);
    assert_eq!(healed.json::<Value>()?["said"]["kind"], json!("text"));
    // Or somebody with full access takes it away, and its author can as well.
    assert_eq!(spoil(comments.answer, "[]").await?, 1);
    let gone = send(&app, &a.owner, Method::DELETE, &answer, Value::Null).await?;
    assert_eq!(gone.status, StatusCode::NO_CONTENT);
    assert_eq!(spoil(comments.question, "[]").await?, 1);
    let question = format!("{}/comments/{}", one(comments.open), comments.question.0);
    let gone = send(&app, &a.member, Method::DELETE, &question, Value::Null).await?;
    assert_eq!(gone.status, StatusCode::NO_CONTENT);
    db.close().await
}
