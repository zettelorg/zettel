//! A thread about words of a page and the mark on those words: one change in two places.

use std::sync::Arc;

use anyhow::{Context as _, Result};
use tokio::sync::broadcast::Receiver;
use uuid::Uuid;
use zettel_api::{
    ApiErrorCode, Block, BlockContent, CommentBody, Inline, Mark, NotificationId, PageId, PartOf,
    ThreadAnchor, ThreadId, ThreadState, Unread, WIRE_LIMITS,
};
use zettel_collab::{Batch, EditName, LogSeq, Plan, Position, Receipt, SaveResult};
use zettel_db::body::{PageContent, Projection};
use zettel_db::comments::{LeftInText, PlacedThread};
use zettel_db::{Committed, Scope, WorkspaceSignal};
use zettel_doc::blocks::KnownThreads;
use zettel_doc::engine::TextRange;
use zettel_test_support::fixtures::{paragraph, words};

use super::support::{Server, batch, end, fresh_client};
use crate::support::{became, begun, refused_as, scope};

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
pub(super) async fn marked(
    server: &Server,
    page: PageId,
    thread: ThreadId,
    key: u8,
) -> Result<Arc<Batch>> {
    marked_with(server, page, thread, named(server, key)).await
}

async fn marked_with(
    server: &Server,
    page: PageId,
    thread: ThreadId,
    receipt: Receipt,
) -> Result<Arc<Batch>> {
    let (mut open, _tab) = server.typist(page, fresh_client()).await?;
    let plan = Plan::mark(thread, TextRange::everything(), Vec::new, receipt, drop);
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
    let listed = server
        .db()
        .threads(reader, page, ThreadState::Open, PartOf::default());
    Ok(listed
        .await?
        .items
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

pub(super) async fn place(server: &Server, page: PageId) -> Result<PlacedThread> {
    place_by(server, &server.scope, page).await
}

async fn place_by(server: &Server, who: &Scope, page: PageId) -> Result<PlacedThread> {
    let said = says(server)?;
    Ok(server.db().place_thread(who, page, &said).await?)
}

/// The thread of a placing, once its mark is stored.
fn there(server: &Server, placed: PlacedThread) -> Result<zettel_api::Thread> {
    let marked = server.db().marked(placed);
    marked.map_err(|placed| anyhow::anyhow!("{:?} is not there", placed.id()))
}

/// A thread about words that is not there and that no server is making, with its comment, as a server before
/// this one has left it.
async fn nobodys(server: &Server, page: PageId) -> Result<()> {
    let rows = "WITH t AS (
                  INSERT INTO comment_threads (workspace_id, id, page_id, anchor, created_by)
                  VALUES ($1::uuid, uuidv7(), $2::uuid, 'placing', $3::uuid)
                  RETURNING workspace_id, id, page_id, created_by)
                INSERT INTO comments (workspace_id, id, page_id, thread_id, author_id, body)
                SELECT t.workspace_id, uuidv7(), t.page_id, t.id, t.created_by,
                       (SELECT body FROM comments LIMIT 1)
                  FROM t";
    let workspace = server.scope.workspace_id().0.to_string();
    let (page, author) = (page.0.to_string(), server.member().0.to_string());
    let ids = [workspace.as_str(), page.as_str(), author.as_str()];
    let made = server.test_db.run(rows, &ids).await?;
    anyhow::ensure!(made == 1, "no comment to copy");
    Ok(())
}

/// So many threads of a page without a word said in them, about `anchor`.
async fn threads(server: &Server, page: PageId, anchor: &str, count: usize) -> Result<()> {
    let rows = "INSERT INTO comment_threads (workspace_id, id, page_id, anchor, created_by)
                SELECT $1::uuid, uuidv7(), $2::uuid, $4, $3::uuid FROM generate_series(1, $5::int)";
    let workspace = server.scope.workspace_id().0.to_string();
    let (page, author) = (page.0.to_string(), server.member().0.to_string());
    let count = count.to_string();
    let values = [workspace.as_str(), &page, &author, anchor, &count];
    server.test_db.run(rows, &values).await?;
    Ok(())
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
        let one = db
            .thread(&server.scope, (page, thread), PartOf::default())
            .await;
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
    let placed = match db.marked(placed) {
        Ok(thread) => anyhow::bail!("{:?} is there before its mark is stored", thread.id),
        Err(placed) => placed,
    };
    assert_eq!(heard(&mut signals), [], "of a thread that is not there");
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

    // Whoever stored the mark has announced what was held back: nobody else knows, and nobody has to ask.
    let told = heard(&mut signals);
    let inbox = WorkspaceSignal::InboxChanged(vec![a.owner.id]);
    assert!(told.contains(&inbox), "{told:?}");
    let is_page = |signal: &WorkspaceSignal| matches!(signal, WorkspaceSignal::Pages(_));
    assert!(told.iter().any(is_page), "{told:?}");

    // Search has read the page before the comment was there. That it has to do so again is stored with the mark: a server
    // that ends here leaves it to the next one.
    let again = "SELECT array_to_string(pages, ' ') FROM search_again";
    let stored_again = server.test_db.texts(again, &[]).await?;
    assert_eq!(stored_again, [Some(page.0.to_string())]);
    assert!(db.read_again_step().await? && !db.read_again_step().await?);
    let anew = WorkspaceSignal::SearchedAnew(vec![page]);
    assert_eq!(heard(&mut signals), [anew]);

    // The same batch once more, as after a commit whose answer was lost, changes nothing and tells nobody.
    assert_eq!(server.save(&[&mark]).await?, [SaveResult::Saved]);
    assert_eq!(server.test_db.texts(stored, &[]).await?, [Some(at)]);
    assert_eq!(rows(&server).await?, count(1, 1, 1));
    assert_eq!(heard(&mut signals), []);
    assert_eq!(server.test_db.texts(again, &[]).await?, []);

    // And whoever asked has the thread for the answer, because the mark is stored and for no other reason.
    let made = there(&server, placed)?;
    assert_eq!((made.id, made.anchor), (thread, about(None)?));
    server.close().await
}

/// A program that starts one has a line about it, which says that it was done once the mark is stored: until then the
/// thread may still come to nothing.
#[tokio::test]
async fn a_thread_that_is_being_placed_is_not_said_to_be_made() -> Result<()> {
    let server = Server::start().await?;
    let (db, page, a) = (server.db(), server.pages.root, &server.world.a);
    server.write(page, &["Some words"]).await?;
    let program = begun(&server.test_db, db, (a, &a.member), "create_thread").await?;
    let placed = place_by(&server, &program, page).await?;
    assert_eq!(became(&server.test_db).await?, "open");
    let mark = marked_with(&server, page, placed.id(), program.receipt()).await?;
    assert_eq!(server.save(&[&mark]).await?, [SaveResult::Saved]);
    assert_eq!(became(&server.test_db).await?, "done");
    there(&server, placed)?;
    server.close().await
}

/// Whoever marks all up to the newest that they have seen marks nothing of a thread that was on its way then,
/// however long its mark waited to be stored: what is told of it comes after all that was told before.
#[tokio::test]
async fn what_is_told_of_words_is_new_once_the_thread_is_there() -> Result<()> {
    let server = Server::start().await?;
    let (db, page) = (server.db(), server.pages.root);
    let a = &server.world.a;
    let owner = scope(db, &a.owner, a.id).await?;
    server.write(page, &["Some words"]).await?;
    let newest = async || -> Result<Uuid> {
        let newest = "SELECT id::text FROM notifications ORDER BY id DESC LIMIT 1";
        let newest = server.test_db.texts(newest, &[]).await?.pop().flatten();
        Ok(newest.context("nobody is told")?.parse()?)
    };

    let placed = place(&server, page).await?;
    let hidden = newest().await?;
    let mark = marked(&server, page, placed.id(), 7).await?;
    let about_page = says(&server)?;
    db.create_thread(&server.scope, page, &about_page).await?;
    let seen = newest().await?;
    assert!(hidden < seen);

    assert_eq!(server.save(&[&mark]).await?, [SaveResult::Saved]);
    assert!(seen < newest().await?);
    let left = db.set_notifications_read(&owner, NotificationId(seen));
    assert_eq!(left.await?, Unread::counted(1));
    // The same batch once more changes no id: somebody may have seen it by now.
    let told = newest().await?;
    assert_eq!(server.save(&[&mark]).await?, [SaveResult::Saved]);
    assert_eq!(newest().await?, told);
    there(&server, placed)?;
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
/// otherwise as soon as nobody is making it, while the server runs. One whose mark may still be stored stays,
/// and is there, and announced, when it is.
#[tokio::test]
async fn a_thread_that_is_never_marked_is_taken_away() -> Result<()> {
    let server = Server::start().await?;
    let (db, page) = (server.db(), server.pages.root);
    server.write(page, &["Some words"]).await?;
    let refused = place(&server, page).await?;
    assert_eq!(rows(&server).await?, count(1, 1, 1));
    db.withdraw_thread(refused).await?;
    assert_eq!(rows(&server).await?, count(0, 0, 0));

    // One that is there stays, whoever withdraws it and whatever is tidied.
    let made = place(&server, page).await?;
    let mark = marked(&server, page, made.id(), 1).await?;
    assert_eq!(server.save(&[&mark]).await?, [SaveResult::Saved]);
    let waiting = place(&server, page).await?;
    for _ in 0..3 {
        nobodys(&server, page).await?;
    }
    assert_eq!(rows(&server).await?, count(5, 5, 2));
    assert_eq!(db.tidy_placings(server.writer()).await?, 3);
    assert_eq!(
        rows(&server).await?,
        count(2, 2, 2),
        "its room may still store it"
    );
    db.withdraw_thread(made).await?;
    assert_eq!(rows(&server).await?, count(2, 2, 2));

    // Whoever made it has stopped waiting, and its mark is stored after that.
    let late = waiting.id();
    drop(waiting);
    assert_eq!(db.tidy_placings(server.writer()).await?, 0);
    assert_eq!(anchors(&server, &server.scope, page).await?.len(), 1);
    let mut signals = db.signals();
    let mark = marked(&server, page, late, 2).await?;
    assert_eq!(server.save(&[&mark]).await?, [SaveResult::Saved]);
    assert_eq!(anchors(&server, &server.scope, page).await?.len(), 2);
    let owner = server.world.a.owner.id;
    let inbox = WorkspaceSignal::InboxChanged(vec![owner]);
    assert!(heard(&mut signals).contains(&inbox));
    assert_eq!(db.tidy_placings(server.writer()).await?, 0);
    assert_eq!(rows(&server).await?, count(2, 2, 2));

    // A server that does not write any more takes nothing away: the one that does may be making it.
    nobodys(&server, page).await?;
    let other = "UPDATE server_writer SET epoch = gen_random_uuid()";
    server.test_db.run(other, &[]).await?;
    assert_eq!(db.tidy_placings(server.writer()).await?, 0);
    assert_eq!(rows(&server).await?, count(3, 3, 2));
    server.close().await
}

/// **A page has room for as many threads as a page may have: those that are there, and those that this server
/// is making.** A row that is neither is nobody's. It takes no room, and it goes while the server runs.
#[tokio::test]
async fn a_page_counts_the_threads_that_are_there_and_those_on_their_way() -> Result<()> {
    let server = Server::start().await?;
    let (db, page) = (server.db(), server.pages.root);
    server.write(page, &["Some words"]).await?;
    let most = WIRE_LIMITS.page_threads;
    let about_page = async || {
        let new = says(&server)?;
        anyhow::Ok(db.create_thread(&server.scope, page, &new).await)
    };

    // As many as a page may have, and nobody makes any of them.
    threads(&server, page, "placing", most).await?;
    let on_its_way = place(&server, page).await?;
    // With the one on its way, one fewer than may be.
    threads(&server, page, "page", most - 2).await?;
    about_page().await??;
    let full = Some(ApiErrorCode::Conflict);
    assert_eq!(refused_as(about_page().await?), full);
    let said = says(&server)?;
    let about_words = db.place_thread(&server.scope, page, &said);
    assert_eq!(refused_as(about_words.await.map(|it| it.id())), full);

    // It is given up, and there is room for one.
    db.withdraw_thread(on_its_way).await?;
    about_page().await??;
    assert_eq!(refused_as(about_page().await?), full);
    let nobodys = u64::try_from(most)?;
    assert_eq!(db.tidy_placings(server.writer()).await?, nobodys);
    assert_eq!(db.tidy_placings(server.writer()).await?, 0);
    let there = "SELECT count(*)::text FROM comment_threads";
    let there = server.test_db.texts(there, &[]).await?;
    assert_eq!(there, [Some(most.to_string())]);
    server.close().await
}

/// Only the marks of threads that are there, or on their way to be, count as lying on the words of a page.
#[tokio::test]
async fn the_threads_beside_a_new_one_are_those_that_are_there_or_on_their_way() -> Result<()> {
    let server = Server::start().await?;
    let (db, page) = (server.db(), server.pages.root);
    let a = &server.world.a;
    let owner = scope(db, &a.owner, a.id).await?;
    server.write(page, &["Some words"]).await?;
    let mut made = Vec::new();
    for key in 1..=2 {
        let placed = place(&server, page).await?;
        let mark = marked(&server, page, placed.id(), key).await?;
        assert_eq!(server.save(&[&mark]).await?, [SaveResult::Saved]);
        made.push(there(&server, placed)?.id);
    }
    let _ = db.delete_thread(&owner, (page, made[0])).await?;
    nobodys(&server, page).await?;
    let about_page = says(&server)?;
    db.create_thread(&server.scope, page, &about_page).await?;

    let new = place(&server, page).await?;
    // The answer is asked when the room comes to the mark, and has whoever began in between.
    let beside = db.threads_beside(&new).await?;
    let other = place(&server, page).await?;
    let mut beside = beside();
    beside.sort();
    let mut expected = [made[1], new.id(), other.id()];
    expected.sort();
    assert_eq!(beside, expected);
    db.withdraw_thread(new).await?;
    db.withdraw_thread(other).await?;
    server.close().await
}

/// Whoever deletes a thread is told whether a mark of it may be in the text, and the same transaction writes
/// down that it is to be taken off: it stays written down until somebody says that it is gone.
#[tokio::test]
async fn a_deleted_thread_writes_down_what_it_leaves_in_the_text() -> Result<()> {
    let server = Server::start().await?;
    let (db, page) = (server.db(), server.pages.root);
    let a = &server.world.a;
    let owner = scope(db, &a.owner, a.id).await?;
    server.write(page, &["Some words"]).await?;
    let placed = place(&server, page).await?;
    let thread = placed.id();
    let mark = marked(&server, page, thread, 1).await?;
    assert_eq!(server.save(&[&mark]).await?, [SaveResult::Saved]);
    let first = there(&server, placed)?.first.id;
    let answer = says(&server)?;
    let answer = db.add_comment(&server.scope, (page, thread), &answer);
    let answer = answer.await?.id;

    let left = db.delete_comment(&server.scope, (page, thread, answer));
    assert_eq!(
        left.await?,
        LeftInText::Nothing,
        "the thread is still there"
    );
    assert_eq!(db.marks_left(None, 10).await?, []);
    let left = db.delete_comment(&server.scope, (page, thread, first));
    let LeftInText::Mark(left) = left.await? else {
        anyhow::bail!("the thread had a mark");
    };
    let body = server.body(page).await?;
    let found = (left.body(), left.thread(), left.deleted_by());
    assert_eq!(found, (body, thread, server.member()));

    let about_page = says(&server)?;
    let about_page = db.create_thread(&server.scope, page, &about_page).await?;
    let nothing = db.delete_thread(&owner, (page, about_page.id)).await?;
    assert_eq!(nothing, LeftInText::Nothing);

    // It is found by whoever looks, as often as they look, and by nobody once it is taken off.
    let written = "SELECT count(*)::text FROM comment_marks_left";
    for _ in 0..2 {
        assert_eq!(db.marks_left(None, 10).await?, [left]);
    }
    assert_eq!(db.marks_left(Some(&left), 10).await?, []);
    let one = [Some("1".to_owned())];
    assert_eq!(server.test_db.texts(written, &[]).await?, one);
    for _ in 0..2 {
        db.mark_taken_off(&left).await?;
        assert_eq!(db.marks_left(None, 10).await?, []);
    }
    let none = [Some("0".to_owned())];
    assert_eq!(server.test_db.texts(written, &[]).await?, none);
    server.close().await
}

/// **Only the mark of a thread that is gone is taken off.** What is written down for a thread that is there is
/// the work of nobody: whoever looks for marks to take off does not find it, so that a line which should not
/// be there costs no thread its words. Once the thread is deleted, it is what the delete writes down.
#[tokio::test]
async fn nothing_is_written_down_as_left_by_a_thread_that_is_there() -> Result<()> {
    let server = Server::start().await?;
    let (db, page) = (server.db(), server.pages.root);
    let a = &server.world.a;
    let owner = scope(db, &a.owner, a.id).await?;
    server.write(page, &["Some words"]).await?;
    let placed = place(&server, page).await?;
    let thread = placed.id();
    let mark = marked(&server, page, thread, 1).await?;
    assert_eq!(server.save(&[&mark]).await?, [SaveResult::Saved]);
    there(&server, placed)?;

    let wrong = "INSERT INTO comment_marks_left (workspace_id, page_id, thread_id, deleted_by)
                 SELECT workspace_id, page_id, id, created_by FROM comment_threads WHERE id = $1::uuid";
    server.test_db.run(wrong, &[&thread.0.to_string()]).await?;
    assert_eq!(db.marks_left(None, 10).await?, []);

    let LeftInText::Mark(left) = db.delete_thread(&owner, (page, thread)).await? else {
        anyhow::bail!("the thread had a mark");
    };
    // The line that was there is the one of this thread: whoever wrote it first is whom the mark goes for.
    let found = db.marks_left(None, 10).await?;
    let found: Vec<_> = found.iter().map(|it| (it.body(), it.thread())).collect();
    assert_eq!(found, [(left.body(), thread)]);
    server.close().await
}
