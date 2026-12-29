//! What is left over of a thread about words: rows whose mark was never stored, and marks whose thread is
//! gone. Neither is anything to anybody, and neither takes room from what is there.

use anyhow::{Context as _, Result};
use axum::http::{Method, StatusCode};
use futures_util::future::join_all;
use serde_json::{Value, json};
use zettel_api::{PageId, Thread, ThreadId};
use zettel_test_support::fixtures::Actor;

use super::{END, START, Stage, about_all, between, line, marked};

fn about_the_page() -> Value {
    json!({ "target": { "on": "page" }, "text": line("About the page") })
}

impl Stage {
    async fn one(&self, sql: &'static str, values: &[&str]) -> Result<String> {
        let rows = self.db.texts(sql, values).await?;
        rows.into_iter().flatten().next().context("no row")
    }

    /// How many threads of the page are written and not there: their words were never marked.
    async fn hidden(&self, page: PageId) -> Result<String> {
        let sql = "SELECT count(*)::text FROM comment_threads
                    WHERE page_id = $1::uuid AND anchor = 'placing'";
        self.one(sql, &[&page.0.to_string()]).await
    }

    /// What the rooms do by themselves, when they start and every hour and soon after something was left:
    /// about threads that are not there, and about marks of threads that are gone. Returns how many threads
    /// went.
    async fn tidy(&self) -> Result<u64> {
        self.app.state()?.collab().tidy_comments().await
    }

    /// How many marks of deleted threads are written down as still to be taken off.
    async fn left(&self) -> Result<String> {
        self.one("SELECT count(*)::text FROM comment_marks_left", &[])
            .await
    }

    /// A request whose answer is looked at as it is, whatever the document says of it.
    async fn status(&self, who: &Actor, method: Method, uri: &str, body: Value) -> Result<u16> {
        let call = self.app.call(method, uri).cookie(who);
        let call = if body.is_null() {
            call
        } else {
            call.json(body.to_string())
        };
        Ok(call.undescribed().await?.status.as_u16())
    }

    /// What is left when a server stops between the two steps of a thread about words: a thread of the guest
    /// like `like`, with one comment that the owner was to be told of, and no mark. Returns the thread and its
    /// comment.
    async fn half_made(&self, page: PageId, like: ThreadId) -> Result<(String, String)> {
        let sql = "WITH t AS (
                     INSERT INTO comment_threads (workspace_id, id, page_id, anchor, created_by)
                     SELECT c.workspace_id, uuidv7(), c.page_id, 'placing', c.author_id
                       FROM comments c WHERE c.thread_id = $1::uuid AND c.page_id = $3::uuid LIMIT 1
                     RETURNING workspace_id, id, page_id, created_by),
                   c AS (
                     INSERT INTO comments (workspace_id, id, page_id, thread_id, author_id, body)
                     SELECT t.workspace_id, uuidv7(), t.page_id, t.id, t.created_by,
                            (SELECT body FROM comments WHERE thread_id = $1::uuid LIMIT 1)
                       FROM t
                     RETURNING workspace_id, id, page_id, thread_id, author_id),
                   n AS (
                     INSERT INTO notifications
                            (workspace_id, id, user_id, kind, page_id, thread_id, comment_id, actor_id)
                     SELECT c.workspace_id, uuidv7(), $2::uuid, 'page_comment', c.page_id, c.thread_id, c.id,
                            c.author_id
                       FROM c
                     RETURNING id)
                   SELECT c.thread_id::text || ' ' || c.id::text FROM c";
        let owner = self.world.a.owner.id.0.to_string();
        let made = self
            .one(sql, &[&like.0.to_string(), &owner, &page.0.to_string()])
            .await?;
        let (thread, comment) = made.split_once(' ').context("two ids")?;
        Ok((thread.to_owned(), comment.to_owned()))
    }
}

/// Every route that names a thread or one of its comments answers for one that is not there as for one that
/// was never written, whoever asks: its author, and somebody else.
#[tokio::test]
async fn a_thread_that_is_not_there_has_no_comment_for_any_route() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let (page, guest) = (stage.pages.extended, &a.guest);
    let real: Thread = stage.start(guest, page, about_the_page()).await?.json()?;
    let (hidden, comment) = stage.half_made(page, real.id).await?;
    let base = stage.uri(page, "/threads");
    let words = json!({ "text": line("Other words") });
    let state = json!({ "state": "resolved" });
    let said = format!("/{hidden}/comments/{comment}");
    for (who, method, rest, body) in [
        (
            stage.member(),
            Method::GET,
            format!("/{hidden}"),
            Value::Null,
        ),
        (
            guest,
            Method::POST,
            format!("/{hidden}/comments"),
            words.clone(),
        ),
        (guest, Method::PUT, format!("/{hidden}/state"), state),
        (guest, Method::PUT, said.clone(), words.clone()),
        (stage.member(), Method::PUT, said.clone(), words),
        (guest, Method::DELETE, said, Value::Null),
        (&a.owner, Method::DELETE, format!("/{hidden}"), Value::Null),
    ] {
        let uri = format!("{base}{rest}");
        let status = stage.status(who, method.clone(), &uri, body).await?;
        assert_eq!(status, 404, "{method} {rest}");
    }
    assert_eq!(stage.hidden(page).await?, "1");
    stage.close().await
}

/// Threads that are not there take no room on a page, and the server that runs takes them away: nothing waits
/// for one to start again.
#[tokio::test]
async fn threads_that_are_not_there_fill_no_page_and_are_taken_away() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let (page, guest) = (stage.pages.extended, &a.guest);
    let fill = "WITH made AS (
                  INSERT INTO comment_threads (workspace_id, id, page_id, anchor, created_by)
                  SELECT $1::uuid, uuidv7(), $2::uuid, 'placing', $3::uuid FROM generate_series(1, 2000)
                  RETURNING 1)
                SELECT count(*)::text FROM made";
    let (workspace, at, by) = (
        a.id.0.to_string(),
        page.0.to_string(),
        guest.id.0.to_string(),
    );
    assert_eq!(stage.one(fill, &[&workspace, &at, &by]).await?, "2000");
    assert_eq!(stage.anchors(page).await?.len(), 0);
    let made = stage.start(guest, page, about_the_page()).await?;
    assert_eq!(made.status, StatusCode::CREATED, "{:?}", made.error());
    // The rooms may have come to it by themselves already: how many go at once is counted where no room is,
    // in the tests of the database.
    stage.tidy().await?;
    assert_eq!(stage.hidden(page).await?, "0");
    assert_eq!(stage.anchors(page).await?.len(), 1);
    stage.close().await
}

/// A request that is refused leaves the inbox of everybody as it was, also of somebody who has as many
/// notifications of this writer as an inbox keeps of one, and also when it is refused by the room, after its
/// thread was written as one that is not there.
#[tokio::test]
async fn a_refused_comment_takes_nothing_out_of_an_inbox() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let (page, guest) = (stage.pages.extended, &a.guest);
    stage.has(page, &[line("Some words")]).await?;
    // As many threads as words may have, and with those about the page as many as an inbox keeps of one.
    for _ in 0..20 {
        stage.started(guest, page).await?;
    }
    for _ in 0..8 {
        let asked = (0..10).map(|_| stage.start(guest, page, about_the_page()));
        for answer in join_all(asked).await {
            assert_eq!(answer?.status, StatusCode::CREATED);
        }
    }
    let told = "SELECT count(*)::text || ' ' || min(id::text) FROM notifications
                 WHERE user_id = $1::uuid AND actor_id = $2::uuid";
    let (owner, by) = (a.owner.id.0.to_string(), guest.id.0.to_string());
    let before = stage.one(told, &[&owner, &by]).await?;
    assert!(before.starts_with("100 "), "{before}");
    // The words are full, which only their room knows: each of these was written, and then taken away.
    let asked = (0..12).map(|_| stage.start(guest, page, about_all()));
    for answer in join_all(asked).await {
        assert_eq!(answer?.status, StatusCode::CONFLICT);
    }
    assert_eq!(stage.hidden(page).await?, "0");
    assert_eq!(stage.one(told, &[&owner, &by]).await?, before);
    // Nothing lies between the end and the start: that is refused before anything is written.
    let nothing = stage.start(guest, page, between(END, START)).await?;
    assert_eq!(nothing.status, StatusCode::BAD_REQUEST);
    assert_eq!(stage.one(told, &[&owner, &by]).await?, before);
    // One that is made pushes the oldest out, as any comment does.
    let made = stage.start(guest, page, about_the_page()).await?;
    assert_eq!(made.status, StatusCode::CREATED);
    let after = stage.one(told, &[&owner, &by]).await?;
    assert!(after.starts_with("100 ") && after != before, "{after}");
    stage.close().await
}

/// **The mark of a deleted thread is taken off its words, and that cannot be lost.** The transaction that
/// deletes the thread writes down that the mark is to go, and only the room that has stored the text
/// without it takes that note away. So a server that stops in between leaves the note, and the rooms find it.
#[tokio::test]
async fn the_mark_of_a_deleted_thread_goes_whatever_stops_in_between() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let (page, guest) = (stage.pages.extended, &a.guest);
    stage.has(page, &[line("Some words")]).await?;
    let first = stage.started(guest, page).await?;
    let second = stage.started(guest, page).await?;
    let on_words = async || {
        let marks = marked(&stage.blocks(page).await?);
        anyhow::Ok(
            marks
                .into_iter()
                .flat_map(|(_, threads)| threads)
                .collect::<Vec<_>>(),
        )
    };
    let mut both = vec![first.id, second.id];
    both.sort();
    assert_eq!(on_words().await?, both);

    // By the route, the mark is gone with the answer, and nothing waits.
    let uri = stage.uri(page, &format!("/threads/{}", first.id.0));
    let gone = stage.status(&a.owner, Method::DELETE, &uri, Value::Null);
    assert_eq!(gone.await?, 204);
    assert_eq!(on_words().await?, [second.id]);
    assert_eq!(stage.left().await?, "0");

    // What the transaction of a delete leaves when the server stops right after it: no thread, the note that
    // its mark is to go, and the mark.
    let deleted = "WITH gone AS (
                     DELETE FROM comment_threads WHERE id = $1::uuid
                     RETURNING workspace_id, page_id, id, created_by),
                   noted AS (
                     INSERT INTO comment_marks_left (workspace_id, page_id, thread_id, deleted_by)
                     SELECT workspace_id, page_id, id, created_by FROM gone RETURNING 1)
                   SELECT count(*)::text FROM noted";
    assert_eq!(stage.one(deleted, &[&second.id.0.to_string()]).await?, "1");
    stage.tidy().await?;
    assert_eq!(on_words().await?, []);
    assert_eq!(stage.left().await?, "0");
    stage.close().await
}

/// The mark of a thread that is gone is the mark of no thread: words that show no thread take a comment,
/// however many such marks they carry.
#[tokio::test]
async fn marks_of_threads_that_are_gone_take_no_room_on_their_words() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let (page, guest) = (stage.pages.extended, &a.guest);
    stage.has(page, &[line("Some words")]).await?;
    for _ in 0..20 {
        stage.started(guest, page).await?;
    }
    // What a server leaves that stops after it has deleted the rows: the marks.
    let gone = "WITH gone AS (DELETE FROM comment_threads WHERE page_id = $1::uuid RETURNING 1)
                SELECT count(*)::text FROM gone";
    assert_eq!(stage.one(gone, &[&page.0.to_string()]).await?, "20");
    assert_eq!(stage.anchors(page).await?.len(), 0);
    let marks = marked(&stage.blocks(page).await?);
    assert_eq!(marks.first().map(|(_, threads)| threads.len()), Some(20));
    let made = stage.start(guest, page, about_all()).await?;
    assert_eq!(made.status, StatusCode::CREATED, "{:?}", made.error());
    stage.close().await
}
