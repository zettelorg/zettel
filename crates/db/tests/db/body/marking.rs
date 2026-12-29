//! A thread about words of a page and the mark on those words: one change in two places.

use std::sync::Arc;

use anyhow::Result;
use tokio::sync::broadcast::Receiver;
use zettel_api::{
    ApiErrorCode, Block, BlockContent, CommentBody, Inline, Mark, PageId, ThreadAnchor, ThreadId,
    ThreadState,
};
use zettel_collab::{Batch, EditName, LogSeq, Plan, Position, Receipt, SaveResult};
use zettel_db::body::{PageContent, Projection};
use zettel_db::comments::{LeftInText, PlacedThread};
use zettel_db::{Committed, Scope, WorkspaceSignal};
use zettel_doc::blocks::KnownThreads;
use zettel_doc::engine::TextRange;
use zettel_test_support::fixtures::{paragraph, words};

use super::support::{Server, batch, end, fresh_client, point};
use crate::support::{refused_as, scope};

/// What somebody says about some words, to the owner of the workspace.
fn says(server: &Server) -> Result<CommentBody> {
    let mut line = words("About this");
    line.push(Inline::Mention {
        id: None,
        user_id: server.world.a.owner.id,
    });
    Ok(CommentBody::try_from(line)?)
}

fn named(server: &Server, key: u8) -> Receipt {
    Receipt {
        name: Some(EditName {
            account: server.member(),
            key: [key; 32],
            request: [key; 32],
        }),
        ..Receipt::default()
    }
}

/// The room of a page marks all of its words for a thread, and nothing is saved.
async fn marked(server: &Server, page: PageId, thread: ThreadId, key: u8) -> Result<Arc<Batch>> {
    let (mut open, _tab) = server.typist(page, fresh_client()).await?;
    let plan = Plan::mark(thread, TextRange::everything(), named(server, key), drop);
    open.edit_as_server(server.member(), plan);
    batch(&open)
}

/// The words of a paragraph, of which some carry the mark of a thread.
fn text(pieces: &[(&str, Option<ThreadId>)]) -> Block {
    let text = pieces.iter().map(|(text, thread)| Inline::Text {
        text: (*text).to_owned(),
        marks: thread
            .map(|thread_id| Mark::Comment { thread_id })
            .into_iter()
            .collect(),
    });
    Block::new(BlockContent::Paragraph {
        text: text.collect(),
    })
}

/// The page is read with these blocks at its last entry.
async fn read_as(server: &Server, page: PageId, blocks: Vec<Block>) -> Result<()> {
    read_before(server, page, 0, blocks).await
}

/// The same at an entry that is so many before the last.
async fn read_before(server: &Server, page: PageId, back: u32, blocks: Vec<Block>) -> Result<()> {
    let body = server.body(page).await?;
    let last = end(&server.read(page).await?);
    let at = Position {
        seq: LogSeq::new(last.seq.get() - back),
        ..last
    };
    let content = PageContent::new(blocks);
    let projection = Projection { at, content };
    let db = server.db();
    db.store_projection(server.writer(), &body, &projection)
        .await?;
    Ok(())
}

/// What the threads of a page are about, as its reader is shown them.
async fn anchors(server: &Server, reader: &Scope, page: PageId) -> Result<Vec<ThreadAnchor>> {
    let listed = server.db().threads(reader, page, ThreadState::Open, None);
    Ok(listed
        .await?
        .threads
        .into_iter()
        .map(|it| it.anchor)
        .collect())
}

/// How many rows the table of threads, of comments and of notifications have.
async fn rows(server: &Server) -> Result<Vec<Option<String>>> {
    let counted = "SELECT (SELECT count(*) FROM comment_threads)::text || ' ' ||
                          (SELECT count(*) FROM comments)::text || ' ' ||
                          (SELECT count(*) FROM notifications)::text";
    server.test_db.texts(counted, &[]).await
}

/// What was announced in the workspace since somebody last listened.
fn heard(signals: &mut Receiver<Arc<Committed>>) -> Vec<WorkspaceSignal> {
    let mut heard = Vec::new();
    while let Ok(committed) = signals.try_recv() {
        if let Committed::Workspace { signals, .. } = &*committed {
            heard.extend(signals.iter().cloned());
        }
    }
    heard
}

fn count(threads: u32, comments: u32, told: u32) -> Vec<Option<String>> {
    vec![Some(format!("{threads} {comments} {told}"))]
}

async fn place(server: &Server, page: PageId) -> Result<PlacedThread> {
    Ok(server
        .db()
        .place_thread(&server.scope, page, &says(server)?)
        .await?)
}

fn about(quote: Option<&str>) -> Result<ThreadAnchor> {
    let quote = quote.map(|quote| quote.to_owned().try_into()).transpose()?;
    Ok(ThreadAnchor::Text { quote })
}

/// **A thread about words is there exactly if its mark was stored.** Until then nobody reads it, nobody is told
/// of it and nobody hears of it, and the transaction that stores the mark is what makes all of that so at
/// once: with the entry of the page that is the mark, and with what the change was named.
#[tokio::test]
async fn a_thread_about_words_is_there_once_its_mark_is_stored_and_not_before() -> Result<()> {
    let server = Server::start().await?;
    let (db, page) = (server.db(), server.pages.root);
    let a = &server.world.a;
    let owner = scope(db, &a.owner, a.id).await?;
    server.write(page, &["Some words"]).await?;
    let unread = db.unread(&owner).await?;
    let mut signals = db.signals();

    let placed = place(&server, page).await?;
    let thread = placed.id();
    assert_eq!(rows(&server).await?, count(1, 1, 1));
    let not_there = async || {
        assert_eq!(anchors(&server, &server.scope, page).await?, []);
        let one = db.thread(&server.scope, (page, thread), None).await;
        assert_eq!(refused_as(one), Some(ApiErrorCode::NotFound));
        let answer = says(&server)?;
        let answered = db.add_comment(&server.scope, (page, thread), &answer);
        assert_eq!(refused_as(answered.await), Some(ApiErrorCode::NotFound));
        let deleted = db.delete_thread(&owner, (page, thread)).await;
        assert_eq!(refused_as(deleted), Some(ApiErrorCode::NotFound));
        assert_eq!(db.unread(&owner).await?, unread);
        let known = db.threads_on(&server.page(page).await?).await?;
        assert_eq!(known, KnownThreads::default());
        anyhow::Ok(())
    };
    not_there().await?;
    assert_eq!(heard(&mut signals), [], "of a thread that is not there");

    // The room has made the mark, and it is not stored.
    let mark = marked(&server, page, thread, 7).await?;
    not_there().await?;
    assert_eq!(server.save(&[&mark]).await?, [SaveResult::Saved]);
    assert_eq!(anchors(&server, &server.scope, page).await?, [about(None)?]);
    assert_ne!(db.unread(&owner).await?, unread);
    let known = db.threads_on(&server.page(page).await?).await?;
    assert_eq!(known, [thread].into_iter().collect());
    let stored = "SELECT marked_generation::text || ' ' || marked_seq::text FROM comment_threads";
    let last = server.log(page).await?.pop().unwrap();
    let at = format!("{} {}", last.0, last.1);
    assert_eq!(server.test_db.texts(stored, &[]).await?, [Some(at.clone())]);
    let made = "SELECT made_kind || ' ' || made_id::text FROM done_changes
                 WHERE get_byte(key_sha256, 0) = 7";
    let made = server.test_db.texts(made, &[]).await?;
    assert_eq!(made, [Some(format!("thread {}", thread.0))]);

    // The same batch once more, as after a commit whose answer was lost, changes nothing.
    assert_eq!(server.save(&[&mark]).await?, [SaveResult::Saved]);
    assert_eq!(server.test_db.texts(stored, &[]).await?, [Some(at)]);
    assert_eq!(rows(&server).await?, count(1, 1, 1));

    // Whoever knows that the mark is stored announces what was held back, and has the thread for the answer.
    let (told, _) = db.tell_placed(placed, point(&server.read(page).await?));
    assert_eq!((told.id, told.anchor), (thread, about(None)?));
    let signals = heard(&mut signals);
    let inbox = WorkspaceSignal::InboxChanged(vec![a.owner.id]);
    assert!(signals.contains(&inbox), "{signals:?}");
    let is_page = |signal: &WorkspaceSignal| matches!(signal, WorkspaceSignal::Pages(_));
    assert!(signals.iter().any(is_page), "{signals:?}");
    server.close().await
}

/// What a page has when it is read says which threads stand on words and on which, and no thread goes because
/// its words went. A mark that names a thread of another page, or no thread, changes nothing anywhere.
#[tokio::test]
async fn a_thread_stands_on_the_words_that_carry_its_mark_and_outlives_them() -> Result<()> {
    let server = Server::start().await?;
    let (page, other) = (server.pages.root, server.pages.child);
    server.write(page, &["Some words"]).await?;
    server.write(other, &["Other words"]).await?;
    let placed = place(&server, page).await?;
    let thread = placed.id();
    let mark = marked(&server, page, thread, 1).await?;

    // The page as it was before the mark says nothing about the thread: it cannot have the mark yet.
    assert_eq!(server.save(&[&mark]).await?, [SaveResult::Saved]);
    let shown = async || anchors(&server, &server.scope, page).await;
    read_before(&server, page, 1, vec![paragraph("Some words")]).await?;
    assert_eq!(shown().await?, [about(None)?]);

    read_as(
        &server,
        page,
        vec![text(&[("Some ", None), ("words", Some(thread))])],
    )
    .await?;
    assert_eq!(shown().await?, [about(Some("words"))?]);

    // The words go, and the thread keeps what they were. Then they are back, and others with them.
    server.write(page, &["More"]).await?;
    read_as(&server, page, vec![paragraph("More")]).await?;
    let detached = ThreadAnchor::Detached {
        quote: Some("words".to_owned().try_into()?),
    };
    assert_eq!(shown().await?, std::slice::from_ref(&detached));
    server.write(page, &["Again"]).await?;
    let back = text(&[("Some w", Some(thread)), ("ords", None)]);
    read_as(&server, page, vec![back.clone()]).await?;
    assert_eq!(shown().await?, [about(Some("Some w"))?]);

    // Another page has the mark of this thread, and one of no thread: neither is anything to anybody.
    let nobody = ThreadId::generate();
    let foreign = text(&[("Other", Some(thread)), (" words", Some(nobody))]);
    read_as(&server, other, vec![foreign]).await?;
    assert_eq!(anchors(&server, &server.scope, other).await?, []);
    assert_eq!(shown().await?, [about(Some("Some w"))?]);
    // Nor does the room of another page make a thread be there that is of this one.
    let second = place(&server, page).await?;
    let elsewhere = marked(&server, other, second.id(), 2).await?;
    assert_eq!(server.save(&[&elsewhere]).await?, [SaveResult::Saved]);
    assert_eq!(shown().await?, [about(Some("Some w"))?]);
    assert_eq!(anchors(&server, &server.scope, other).await?, []);
    server.db().withdraw_thread(second).await?;
    assert_eq!(rows(&server).await?, count(1, 1, 1));
    drop(placed);
    server.close().await
}

/// A thread whose words were never marked is taken away: at once by whoever knows that they never will be, and
/// otherwise when the server that wrote it is no more. One whose mark may still be stored stays.
#[tokio::test]
async fn a_thread_that_is_never_marked_is_taken_away() -> Result<()> {
    let server = Server::start().await?;
    let (db, page) = (server.db(), server.pages.root);
    server.write(page, &["Some words"]).await?;
    let refused = place(&server, page).await?;
    assert_eq!(rows(&server).await?, count(1, 1, 1));
    db.withdraw_thread(refused).await?;
    assert_eq!(rows(&server).await?, count(0, 0, 0));

    // One that is there stays, whoever withdraws it and whatever is cleaned up.
    let there = place(&server, page).await?;
    let mark = marked(&server, page, there.id(), 1).await?;
    assert_eq!(server.save(&[&mark]).await?, [SaveResult::Saved]);
    let left = place(&server, page).await?;
    let on_its_way = left.id();
    db.clean_up().await;
    assert_eq!(
        rows(&server).await?,
        count(2, 2, 2),
        "its room may still store it"
    );
    db.withdraw_thread(there).await?;
    assert_eq!(rows(&server).await?, count(2, 2, 2));

    // Another server writes from now on: nothing of this one's rooms is ever stored.
    let later = "UPDATE server_writer SET started_at = now() + interval '1 minute'";
    server.test_db.run(later, &[]).await?;
    db.clean_up().await;
    assert_eq!(rows(&server).await?, count(1, 1, 1));
    let gone = db.thread(&server.scope, (page, on_its_way), None).await;
    assert_eq!(refused_as(gone), Some(ApiErrorCode::NotFound));
    assert_eq!(anchors(&server, &server.scope, page).await?.len(), 1);
    drop(left);
    server.close().await
}

/// Whoever deletes a thread is told whether a mark of it may be in the text, so that it is taken off.
#[tokio::test]
async fn a_deleted_thread_says_what_it_leaves_in_the_text() -> Result<()> {
    let server = Server::start().await?;
    let (db, page) = (server.db(), server.pages.root);
    let a = &server.world.a;
    let owner = scope(db, &a.owner, a.id).await?;
    server.write(page, &["Some words"]).await?;
    let placed = place(&server, page).await?;
    let thread = placed.id();
    let mark = marked(&server, page, thread, 1).await?;
    assert_eq!(server.save(&[&mark]).await?, [SaveResult::Saved]);
    let answer = says(&server)?;
    let answer = db.add_comment(&server.scope, (page, thread), &answer);
    let answer = answer.await?.id;
    let first = db
        .thread(&owner, (page, thread), None)
        .await?
        .thread
        .first
        .id;

    let left = db.delete_comment(&server.scope, (page, thread, answer));
    assert_eq!(
        left.await?,
        LeftInText::Nothing,
        "the thread is still there"
    );
    let left = db.delete_comment(&server.scope, (page, thread, first));
    let body = server.body(page).await?;
    assert_eq!(left.await?, LeftInText::Mark { body, thread });

    let about_page = zettel_api::NewThread {
        target: zettel_api::ThreadTarget::Page,
        text: says(&server)?,
    };
    let about_page = db.create_thread(&server.scope, page, &about_page).await?;
    let left = db.delete_thread(&owner, (page, about_page.id)).await?;
    assert_eq!(left, LeftInText::Nothing);
    drop(placed);
    server.close().await
}
