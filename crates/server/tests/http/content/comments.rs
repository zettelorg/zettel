//! A comment thread about words of a page: what whoever comments causes in the text, and what they cannot.

use anyhow::{Context as _, Result};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_api::{
    ApiErrorCode, ChangeKey, Inline, Mark, MarkdownLoss, PageBody, PageId, RestoredVersion, Thread,
    ThreadAnchor, ThreadId, ThreadList, TokenScope, VersionCause, VersionId, VersionList,
};
use zettel_test_support::fixtures::Actor;

use super::support::{Stage, until};
use crate::support::Answer;

/// The start and the end of all the text of a page, as an editor names them.
const START: &str = "010764656661756c7441";
const END: &str = "010764656661756c7400";

fn line(text: &str) -> Value {
    json!([{ "type": "text", "text": text, "marks": [] }])
}

/// A thread about the words between two places.
fn between(start: &str, end: &str) -> Value {
    json!({ "start": start, "end": end, "text": line("What about this?") })
}

fn about_all() -> Value {
    between(START, END)
}

/// The place before a letter that a browser has typed, or one that nobody has.
fn place(client: u8, clock: u8) -> String {
    format!("00{client:02x}{clock:02x}")
}

fn paragraphs(lines: &[Value]) -> Value {
    let blocks = lines.iter().map(|text| {
        let content = json!({ "type": "paragraph", "text": text });
        json!({ "id": null, "indent": 0, "content": content })
    });
    blocks.collect()
}

/// The pieces of text of a page, each with the threads whose marks it carries.
fn marked(body: &PageBody) -> Vec<(String, Vec<ThreadId>)> {
    let lines = body.blocks.iter().filter_map(|it| it.content.as_line());
    let pieces = lines.flat_map(|(_, line)| line).filter_map(|piece| {
        let Inline::Text { text, marks } = piece else {
            return None;
        };
        let threads = marks.iter().filter_map(|mark| match mark {
            Mark::Comment { thread_id } => Some(*thread_id),
            Mark::Bold
            | Mark::Italic
            | Mark::Underline
            | Mark::Strike
            | Mark::Code
            | Mark::Math
            | Mark::Link { .. }
            | Mark::Color { .. } => None,
        });
        let mut threads: Vec<_> = threads.collect();
        threads.sort();
        Some((text.clone(), threads))
    });
    pieces.collect()
}

impl Stage {
    /// The page has these lines and nothing else, by the member.
    async fn has(&self, page: PageId, lines: &[Value]) -> Result<()> {
        let body = json!({ "mode": "replace", "blocks": paragraphs(lines), "expected": null });
        let written = self.write_blocks(page, body).await?;
        anyhow::ensure!(written.status == StatusCode::OK, "{:?}", written.error());
        Ok(())
    }

    async fn start(&self, who: &Actor, page: PageId, thread: Value) -> Result<Answer> {
        self.ask(who, Method::POST, (page, "/threads"), thread)
            .await
    }

    async fn started(&self, who: &Actor, page: PageId) -> Result<Thread> {
        let made = self.start(who, page, about_all()).await?;
        anyhow::ensure!(made.status == StatusCode::CREATED, "{:?}", made.error());
        made.json()
    }

    /// What the threads of a page are about, as its member is shown them.
    async fn anchors(&self, page: PageId) -> Result<Vec<(ThreadId, ThreadAnchor)>> {
        let list = self.ask(self.member(), Method::GET, (page, "/threads"), Value::Null);
        let list: ThreadList = list.await?.json()?;
        Ok(list
            .items
            .into_iter()
            .map(|it| (it.id, it.anchor))
            .collect())
    }

    /// Waits until the threads of a page are shown as being about this.
    async fn until_about(&self, page: PageId, expected: &[(ThreadId, ThreadAnchor)]) -> Result<()> {
        until(async || Ok(self.anchors(page).await? == expected)).await
    }

    /// What the tables have of threads, of comments and of what people were told, and the log of the page.
    async fn stored(&self, page: PageId) -> Result<Vec<Option<String>>> {
        let counted = "SELECT (SELECT count(*) FROM comment_threads)::text || ' ' ||
                              (SELECT count(*) FROM comments)::text || ' ' ||
                              (SELECT count(*) FROM notifications)::text || ' ' ||
                              (SELECT count(*) FROM page_doc_update WHERE page_id = $1::uuid)::text";
        self.db.texts(counted, &[&page.0.to_string()]).await
    }

    /// When the page was edited last and by whom, as its row says.
    async fn edited(&self, page: PageId) -> Result<Vec<Option<String>>> {
        let edited =
            "SELECT updated_at::text || ' ' || coalesce(edited_by::text, 'nobody') || ' ' ||
                             coalesce(edited_via, 'browser')
                        FROM pages WHERE id = $1::uuid";
        self.db.texts(edited, &[&page.0.to_string()]).await
    }

    /// The version from before the last replacement. The room may have kept that one by itself already, and others.
    async fn replaced(&self, page: PageId) -> Result<VersionId> {
        let list = self.ask(self.member(), Method::GET, (page, "/versions"), Value::Null);
        let list: VersionList = list.await?.json()?;
        let mut newest_first = list.items.iter();
        let replaced = newest_first.find(|it| it.cause == VersionCause::BeforeReplace);
        Ok(replaced
            .context("the version before the replacement is kept")?
            .id)
    }
}

fn quote(words: &str) -> Result<ThreadAnchor> {
    Ok(ThreadAnchor::Text {
        quote: Some(words.to_owned().try_into()?),
    })
}

/// **Whoever may comment and not edit causes one thing in the text of a page: the mark of their own new thread,
/// on words that are there.** No letter is another one, no block, and no other mark, and nobody has edited the
/// page by it: its date and its last editor are what they were, and the entry of the log is the server's own.
#[tokio::test]
async fn a_comment_about_words_marks_them_and_changes_nothing_else() -> Result<()> {
    let stage = Stage::new().await?;
    let (page, guest) = (stage.pages.extended, &stage.world.a.guest);
    let bold = json!([
        { "type": "text", "text": "Some ", "marks": [] },
        { "type": "text", "text": "words", "marks": [{ "type": "bold" }] },
    ]);
    stage.has(page, &[bold, line("and more")]).await?;
    let member = stage.member().id.0.to_string();
    let by_member = async || {
        Ok(stage.edited(page).await?[0]
            .as_ref()
            .is_some_and(|it| it.contains(&member)))
    };
    until(by_member).await?;
    let (read, edited) = (stage.blocks(page).await?, stage.edited(page).await?);
    let before = stage.stored(page).await?;

    let made = stage.started(guest, page).await?;
    assert_eq!(made.anchor, ThreadAnchor::Text { quote: None });
    let now = stage.blocks(page).await?;
    let thread = vec![made.id];
    let all = ["Some ", "words", "and more"].map(|text| (text.to_owned(), thread.clone()));
    assert_eq!(marked(&now), all);
    // Without the mark it is the page that it was.
    let mut plain = json!(now.blocks);
    for block in plain.as_array_mut().into_iter().flatten() {
        for piece in block["content"]["text"]
            .as_array_mut()
            .into_iter()
            .flatten()
        {
            let marks = piece["marks"].as_array_mut().context("no marks")?;
            marks.retain(|mark| mark["type"] != "comment");
        }
    }
    assert_eq!(plain, json!(read.blocks));

    // One entry more, which nobody wrote.
    let writers = "SELECT coalesce(author_id::text, 'the server') FROM page_doc_update
                    WHERE page_id = $1::uuid ORDER BY generation DESC, seq DESC LIMIT 2";
    let writers = stage.db.texts(writers, &[&page.0.to_string()]).await?;
    assert_eq!(writers, [Some("the server".to_owned()), Some(member)]);
    let entries = |stored: &[Option<String>]| {
        let stored = stored[0].clone().unwrap_or_default();
        stored
            .rsplit(' ')
            .next()
            .and_then(|it| it.parse::<u32>().ok())
    };
    let after = stage.stored(page).await?;
    assert_eq!(entries(&after), entries(&before).map(|it| it + 1));

    // The page is read with the mark, and the thread is about those words. Nobody has edited the page.
    stage
        .until_about(page, &[(made.id, quote("Some words and more")?)])
        .await?;
    assert_eq!(stage.edited(page).await?, edited);
    stage.close().await
}

/// What is no range that a comment can be about is refused by what is wrong with it, and nothing is there
/// afterwards: no thread, no comment, nobody who was told, and no entry in the log of the page.
#[tokio::test]
async fn words_that_take_no_comment_are_refused_and_nothing_is_left() -> Result<()> {
    let stage = Stage::new().await?;
    let (page, guest) = (stage.pages.extended, &stage.world.a.guest);
    stage.has(page, &[line("Some words")]).await?;
    let before = stage.stored(page).await?;
    for (thread, status, code, field) in [
        // No places at all.
        (
            between("ff", END),
            400,
            ApiErrorCode::BadRequest,
            Some("start"),
        ),
        (
            between(START, "0102"),
            400,
            ApiErrorCode::BadRequest,
            Some("start"),
        ),
        // Places that this page does not have.
        (
            between(&place(9, 3), &place(9, 5)),
            409,
            ApiErrorCode::Conflict,
            None,
        ),
        (
            between(START, &place(9, 5)),
            409,
            ApiErrorCode::Conflict,
            None,
        ),
        // The end, and then the start: nothing lies between them.
        (
            between(END, START),
            400,
            ApiErrorCode::BadRequest,
            Some("start"),
        ),
    ] {
        let refused = stage.start(guest, page, thread.clone()).await?;
        assert_eq!(refused.refused_as()?, (status, code), "{thread}");
        assert_eq!(refused.error()?.field.as_deref(), field, "{thread}");
    }
    // What is not hex digits is no place either, and is refused when it is read.
    for start in ["", "0", "0G", "AB", &"00".repeat(65)] {
        let refused = stage.start(guest, page, between(start, END)).await?;
        assert_eq!(
            refused.refused_as()?,
            (400, ApiErrorCode::BadRequest),
            "{start}"
        );
    }
    assert_eq!(stage.stored(page).await?, before);
    assert_eq!(stage.anchors(page).await?, []);

    // More text than one comment is about, and a page without a letter.
    let long = "word ".repeat(1_001);
    stage.has(page, &[line(&long)]).await?;
    let before = stage.stored(page).await?;
    let refused = stage.start(guest, page, about_all()).await?;
    assert_eq!(refused.refused_as()?, (400, ApiErrorCode::BadRequest));
    assert_eq!(refused.error()?.field.as_deref(), Some("start"));
    assert_eq!(stage.stored(page).await?, before);
    stage.has(page, &[]).await?;
    let before = stage.stored(page).await?;
    let refused = stage.start(guest, page, about_all()).await?;
    assert_eq!(refused.refused_as()?, (400, ApiErrorCode::BadRequest));
    assert_eq!(stage.stored(page).await?, before);

    // Whoever may not comment hears that, whatever they send, and not what is wrong with it.
    let child = stage.pages.child;
    for thread in [about_all(), between("ff", END)] {
        let hidden = stage.start(guest, child, thread).await?;
        assert_eq!(hidden.refused_as()?, (404, ApiErrorCode::NotFound));
    }
    let trashed = stage.start(stage.member(), stage.pages.trashed, between("ff", END));
    assert_eq!(trashed.await?.error()?.code, ApiErrorCode::PageTrashed);
    // The same for an admin whom the page is closed to, for somebody of another workspace, and for a program
    // that may only read.
    let a = &stage.world.a;
    let closed = stage.start(&a.admin, stage.pages.restricted, between("ff", END));
    assert_eq!(closed.await?.refused_as()?, (404, ApiErrorCode::NotFound));
    let stranger = stage
        .start(&stage.world.b.member, page, about_all())
        .await?;
    assert_eq!(stranger.status, StatusCode::NOT_FOUND);
    let reading = a.api_token(&stage.db, guest, TokenScope::Read).await?;
    let at = (page, "/threads");
    let program = stage.ask_with(&reading, Method::POST, at, between("ff", END));
    assert_eq!(program.await?.status, StatusCode::FORBIDDEN);
    assert_eq!(stage.stored(page).await?, before);
    stage.close().await
}

/// The request that comes twice makes one thread, and marks once.
#[tokio::test]
async fn a_comment_about_words_that_is_sent_twice_is_made_once() -> Result<()> {
    let stage = Stage::new().await?;
    let (page, guest) = (stage.pages.extended, &stage.world.a.guest);
    stage.has(page, &[line("Some words")]).await?;
    let before = stage.stored(page).await?;
    let key = ChangeKey::generate();
    let send = async || {
        let call = stage.app.call(Method::POST, &stage.uri(page, "/threads"));
        let call = call.cookie(guest).key(key).json(about_all().to_string());
        call.send().await
    };
    let first = send().await?;
    assert_eq!(first.status, StatusCode::CREATED);
    let made: Thread = first.json()?;
    let once = stage.stored(page).await?;
    assert_ne!(once, before);
    let second = send().await?;
    assert_eq!(second.error()?.code, ApiErrorCode::AlreadyDone);
    let told = String::from_utf8_lossy(&second.body);
    assert!(told.contains(&made.id.0.to_string()), "{told}");
    assert_eq!(stage.stored(page).await?, once);
    let marks = marked(&stage.blocks(page).await?);
    assert_eq!(marks, [("Some words".to_owned(), vec![made.id])]);
    stage.close().await
}

/// **Two people who comment on the same words at the same moment lose neither comment**: each has a thread, each
/// thread its mark on all of the words, and whoever lists the threads is told of two.
#[tokio::test]
async fn two_comments_on_the_same_words_at_once_are_both_there() -> Result<()> {
    let stage = Stage::new().await?;
    let (page, guest) = (stage.pages.extended, &stage.world.a.guest);
    stage.has(page, &[line("Some words")]).await?;
    let (one, two) = tokio::try_join!(
        stage.started(guest, page),
        stage.started(stage.member(), page)
    )?;
    let mut both = [one.id, two.id];
    both.sort();
    let words = [("Some words".to_owned(), both.to_vec())];
    assert_eq!(marked(&stage.blocks(page).await?), words);
    let about = both.map(|thread| quote("Some words").map(|words| (thread, words)));
    let about: Vec<_> = about.into_iter().collect::<Result<_>>()?;
    stage.until_about(page, &about).await?;
    let list = stage.ask(guest, Method::GET, (page, "/threads"), Value::Null);
    let list: ThreadList = list.await?.json()?;
    assert_eq!(list.open_threads, 2);
    stage.close().await
}

/// A thread that is deleted takes its mark off the words, by whichever way it goes.
#[tokio::test]
async fn a_thread_that_is_deleted_takes_its_mark_off_the_words() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let (page, guest) = (stage.pages.extended, &a.guest);
    stage.has(page, &[line("Some words")]).await?;
    let (one, two) = (
        stage.started(guest, page).await?,
        stage.started(guest, page).await?,
    );
    let mut both = vec![one.id, two.id];
    both.sort();
    let words = |threads: &[ThreadId]| [("Some words".to_owned(), threads.to_vec())];
    assert_eq!(marked(&stage.blocks(page).await?), words(&both));

    // With full access, the whole thread.
    let whole = format!("/threads/{}", one.id.0);
    let gone = stage.ask(&a.owner, Method::DELETE, (page, &whole), Value::Null);
    assert_eq!(gone.await?.status, StatusCode::NO_CONTENT);
    assert_eq!(marked(&stage.blocks(page).await?), words(&[two.id]));
    // Its last comment, by whoever wrote it.
    let last = format!("/threads/{}/comments/{}", two.id.0, two.first.id.0);
    let gone = stage.ask(guest, Method::DELETE, (page, &last), Value::Null);
    assert_eq!(gone.await?.status, StatusCode::NO_CONTENT);
    assert_eq!(marked(&stage.blocks(page).await?), words(&[]));
    assert_eq!(stage.anchors(page).await?, []);
    stage.close().await
}

/// An older version comes back with the marks of the threads that are still there, where it has them, and with
/// none of a thread that was deleted since. Whoever replaces the text may put a thread of the page on words,
/// and no other.
#[tokio::test]
async fn text_that_comes_back_has_the_marks_of_threads_that_are_there() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let (page, guest) = (stage.pages.extended, &a.guest);
    stage.has(page, &[line("Some words")]).await?;
    let kept = stage.started(guest, page).await?;
    let deleted = stage.started(stage.member(), page).await?;
    let elsewhere = stage.started(stage.member(), stage.pages.shared).await;
    let mut both = vec![kept.id, deleted.id];
    both.sort();
    assert_eq!(
        marked(&stage.blocks(page).await?),
        [("Some words".to_owned(), both)]
    );

    let mut standing = vec![
        (kept.id, quote("Some words")?),
        (deleted.id, quote("Some words")?),
    ];
    standing.sort_by_key(|(id, _)| *id);
    stage.until_about(page, &standing).await?;

    // The words go, and both threads are without them.
    stage.has(page, &[line("Other text")]).await?;
    let was = |thread: &Thread| -> Result<_> {
        let quote = Some("Some words".to_owned().try_into()?);
        Ok((thread.id, ThreadAnchor::Detached { quote }))
    };
    let mut detached = vec![was(&kept)?, was(&deleted)?];
    detached.sort_by_key(|(id, _)| *id);
    stage.until_about(page, &detached).await?;
    let before_that = stage.replaced(page).await?;
    let whole = format!("/threads/{}", deleted.id.0);
    let gone = stage.ask(&a.owner, Method::DELETE, (page, &whole), Value::Null);
    assert_eq!(gone.await?.status, StatusCode::NO_CONTENT);

    let restore = format!("/versions/{}/restore", before_that.0);
    let restored = stage.ask(stage.member(), Method::POST, (page, &restore), Value::Null);
    let restored: RestoredVersion = restored.await?.json()?;
    assert_eq!(restored.lost, [MarkdownLoss::Comment]);
    let back = stage.blocks(page).await?;
    assert_eq!(marked(&back), [("Some words".to_owned(), vec![kept.id])]);
    stage
        .until_about(page, &[(kept.id, quote("Some words")?)])
        .await?;

    // A program that replaces the text names the thread of this page on any words, and no other thread.
    let on = |text: &str, thread: ThreadId| {
        let comment = json!({ "type": "comment", "thread_id": thread });
        json!([{ "type": "text", "text": text, "marks": [comment] }])
    };
    let replace =
        |text: Value| json!({ "mode": "replace", "blocks": paragraphs(&[text]), "expected": null });
    let mut strangers = vec![deleted.id, ThreadId::generate()];
    strangers.extend(elsewhere.ok().map(|thread| thread.id));
    assert_eq!(strangers.len(), 3, "the member comments on the other page");
    for stranger in strangers {
        let refused = stage
            .write_blocks(page, replace(on("Mine now", stranger)))
            .await?;
        assert_eq!(refused.refused_as()?, (400, ApiErrorCode::BadRequest));
        assert_eq!(refused.error()?.field.as_deref(), Some("blocks"));
    }
    assert_eq!(stage.blocks(page).await?.blocks, back.blocks);
    let moved = stage
        .write_blocks(page, replace(on("New words", kept.id)))
        .await?;
    assert_eq!(moved.status, StatusCode::OK);
    stage
        .until_about(page, &[(kept.id, quote("New words")?)])
        .await?;
    stage.close().await
}

mod not_there;
mod quotes;
