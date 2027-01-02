//! Several pages in one save, and each with an end of its own.

use std::sync::Arc;

use anyhow::Result;
use sqlx::{Connection as _, PgConnection};
use uuid::Uuid;
use zettel_api::{FileId, PageId, UserId};
use zettel_collab::{
    Batch, EditMakes, EditName, Output, Plan, Receipt, SaveResult, StartOverReason,
};
use zettel_db::DbError;
use zettel_db::body::{
    BodyRef, Damage, DamagedBody, NewBody, PageContent, Restart, SaveError, start,
};
use zettel_test_support::fixtures::paragraph;
use zettel_test_support::open_page::OpenPage;

use super::support::{FIRST, Server, batch, end, fresh_client};

/// Pages of the fixtures that have a body or none, and that everybody can type on.
async fn three(server: &Server) -> Result<[(OpenPage, Arc<Batch>); 3]> {
    let pages = &server.pages;
    Ok([
        typed(server, pages.restricted).await?,
        typed(server, pages.child).await?,
        typed(server, pages.extended).await?,
    ])
}

async fn typed(server: &Server, page: PageId) -> Result<(OpenPage, Arc<Batch>)> {
    let (mut open, mut tab) = server.typist(page, fresh_client()).await?;
    open.type_line(&mut tab, "New")?;
    let batch = batch(&open)?;
    Ok((open, batch))
}

#[tokio::test]
async fn several_pages_are_saved_together() -> Result<()> {
    let server = Server::start().await?;
    let [(mut a, one), (_, two), (_, three)] = three(&server).await?;
    let saved = server.save(&[&one, &two, &three]).await?;
    assert_eq!(saved, [SaveResult::Saved; 3]);
    let pages = &server.pages;
    assert_eq!(server.lines(pages.restricted).await?, ["New"]);
    let expected = ["New", "The first line", "The second line"];
    assert_eq!(server.lines(pages.child).await?, expected);
    assert_eq!(server.lines(pages.extended).await?[0], "New");
    assert_eq!(server.read(pages.child).await?.last.seq.get(), 3);

    // Who wrote it, and which server.
    let stored: Vec<(Option<Uuid>, Uuid)> =
        sqlx::query_as("SELECT author_id, writer FROM page_doc_update WHERE page_id = $1")
            .bind(pages.restricted.0)
            .fetch_all(server.test_db.pool())
            .await?;
    let epoch = server.writer().epoch().0;
    assert_eq!(stored, [(Some(server.member().0), epoch)]);
    a.ended(one.ended(SaveResult::Saved));
    assert!(a.is_saved());
    server.close().await
}

#[tokio::test]
async fn nothing_to_save_is_no_error() -> Result<()> {
    let server = Server::start().await?;
    assert_eq!(server.save(&[]).await?, []);
    server.close().await
}

/// Whoever holds the lock keeps it until the end of the test: a save that waited for it would fail.
#[tokio::test]
async fn a_locked_page_is_skipped_and_the_others_are_saved() -> Result<()> {
    let server = Server::start().await?;
    let [(_, one), (_, two), (_, three)] = three(&server).await?;
    let mut other = server.test_db.pool().begin().await?;
    sqlx::query("SELECT 1 FROM page_doc WHERE page_id = $1 FOR NO KEY UPDATE")
        .bind(server.pages.child.0)
        .execute(&mut *other)
        .await?;
    let saved = server.save(&[&one, &two, &three]).await?;
    let expected = [SaveResult::Saved, SaveResult::Locked, SaveResult::Saved];
    assert_eq!(saved, expected);
    assert_eq!(server.save(&[&two]).await?, [SaveResult::Locked]);
    other.rollback().await?;
    assert_eq!(server.save(&[&two]).await?, [SaveResult::Saved]);
    server.close().await
}

/// An import holds the lock of the workspace, and a move the rows of its pages.
#[tokio::test]
async fn a_save_waits_for_nobody_who_works_on_the_tree() -> Result<()> {
    let server = Server::start().await?;
    let [(_, one), (_, two), (_, three)] = three(&server).await?;
    let mut other = server.test_db.pool().begin().await?;
    for sql in [
        "SELECT 1 FROM workspaces FOR NO KEY UPDATE",
        "UPDATE pages SET position = position || 'a', updated_at = now()",
    ] {
        sqlx::query(sql).execute(&mut *other).await?;
    }
    let saved = server.save(&[&one, &two, &three]).await?;
    assert_eq!(saved, [SaveResult::Saved; 3]);
    other.rollback().await?;
    server.close().await
}

#[tokio::test]
async fn a_page_that_is_gone_or_has_another_document_ends_alone() -> Result<()> {
    let server = Server::start().await?;
    let [(_, one), (_, two), (_, three)] = three(&server).await?;
    let pages = &server.pages;
    server
        .run("DELETE FROM pages WHERE id = $1", pages.restricted)
        .await?;
    server
        .run(
            "UPDATE page_doc SET generation = 2 WHERE page_id = $1",
            pages.child,
        )
        .await?;
    let saved = server.save(&[&one, &two, &three]).await?;
    let expected = [SaveResult::Gone, SaveResult::Replaced, SaveResult::Saved];
    assert_eq!(saved, expected);
    assert_eq!(server.log(pages.child).await?, [(1, 1), (1, 2)]);
    server.close().await
}

/// Nobody waited until the copies of the database had the empty document, and one of them has taken over. The page is
/// there, so what somebody types in it is stored, and nobody hears that it is gone.
#[tokio::test]
async fn an_empty_document_that_was_lost_is_made_again_by_the_first_save() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.restricted;
    let (_, first) = typed(&server, page).await?;
    server
        .run("DELETE FROM page_doc WHERE page_id = $1", page)
        .await?;
    let mut other = server.test_db.pool().begin().await?;
    sqlx::query("SELECT 1 FROM pages WHERE id = $1 FOR UPDATE")
        .bind(page.0)
        .execute(&mut *other)
        .await?;
    // Whoever deletes the page has it like this, and may let go of it.
    assert_eq!(server.save(&[&first]).await?, [SaveResult::Locked]);
    other.rollback().await?;
    assert_eq!(server.save(&[&first]).await?, [SaveResult::Saved]);
    assert_eq!(server.lines(page).await?, ["New"]);
    server.close().await
}

#[tokio::test]
async fn nothing_is_added_to_a_body_that_cannot_be_read() -> Result<()> {
    let server = Server::start().await?;
    let [(_, one), (_, two), _] = three(&server).await?;
    let body = server.body(server.pages.child).await?;
    let damaged = DamagedBody {
        generation: two.body().generation,
        damage: Damage::Log,
    };
    let marked = server.db().mark_damaged(server.writer(), &body, damaged);
    assert!(marked.await?);
    let saved = server.save(&[&one, &two]).await?;
    assert_eq!(saved, [SaveResult::Saved, SaveResult::Damaged]);
    assert_eq!(server.log(server.pages.child).await?.len(), 2);
    server.close().await
}

/// The answer to the first save was lost, and the room sends the same batch again.
#[tokio::test]
async fn the_same_bytes_again_are_saved_once() -> Result<()> {
    let server = Server::start().await?;
    let [(_, one), (_, two), _] = three(&server).await?;
    assert_eq!(server.save(&[&two]).await?, [SaveResult::Saved]);
    let again = server.save(&[&one, &two]).await?;
    assert_eq!(again, [SaveResult::Saved; 2]);
    let entries = server.log(server.pages.child).await?;
    assert_eq!(entries, [(1, 1), (1, 2), (1, 3)]);
    server.close().await
}

/// Two rooms that do not know of each other give the same numbers to different edits.
#[tokio::test]
async fn other_bytes_under_the_same_numbers_are_a_conflict_and_leave_nothing() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    let (mut first, mut ana) = server.typist(page, 11).await?;
    let (mut second, mut bob) = server.typist(page, 12).await?;
    let [(_, other), ..] = three(&server).await?;
    first.type_line(&mut ana, "Of Ana")?;
    second.type_line(&mut bob, "Of Bob")?;
    second.type_line(&mut bob, "Of Bob, too")?;
    server.save_all(&mut first).await?;

    let refused = batch(&second)?;
    assert_eq!(refused.rows().count(), 2);
    let saved = server.save(&[&refused, &other]).await?;
    assert_eq!(saved, [SaveResult::Conflict, SaveResult::Saved]);
    assert_eq!(
        server.log(page).await?.len(),
        3,
        "the second row is not there"
    );
    let body = server.body(page).await?;
    let generation = refused.body().generation;
    let owner = server.db().client_owner(&body, generation, bob.client);
    assert_eq!(owner.await?, None);

    // The room reads the page again, and nothing is lost.
    second.ended(refused.ended(SaveResult::Conflict));
    assert!(
        matches!(second.said.last(), Some(Output::Reload(_))),
        "{:?}",
        second.said
    );
    second.reload(server.read_for_room(page).await?);
    server.save_all(&mut second).await?;
    let lines = server.lines(page).await?;
    for line in ["Of Ana", "Of Bob", "Of Bob, too", "The first line"] {
        assert!(lines.iter().any(|found| found == line), "{lines:?}");
    }
    server.close().await
}

/// As many rows, under the same numbers, and not the same: to call that "Saved" would lose the text. Neither
/// is it if another start of the server has written them.
#[tokio::test]
async fn as_many_other_rows_are_not_taken_for_a_repeat() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    let (mut first, mut ana) = server.typist(page, 11).await?;
    let (mut second, mut bob) = server.typist(page, 12).await?;
    first.type_line(&mut ana, "Of Ana")?;
    second.type_line(&mut bob, "Of Bob")?;
    let (theirs, ours) = (batch(&first)?, batch(&second)?);
    assert_eq!(server.save(&[&theirs]).await?, [SaveResult::Saved]);
    assert_eq!(server.save(&[&ours]).await?, [SaveResult::Conflict]);
    assert_eq!(server.save(&[&theirs]).await?, [SaveResult::Saved]);
    server
        .run(
            "UPDATE page_doc_update SET writer = uuidv7() WHERE page_id = $1 AND seq = 3",
            page,
        )
        .await?;
    assert_eq!(server.save(&[&theirs]).await?, [SaveResult::Conflict]);
    server.close().await
}

/// Who asks next finds what the answer has said, and not the page that a save which stored nothing has still locked. The
/// connection of that one is given back by a task of its own, and until then nothing would be undone.
#[tokio::test]
async fn an_answer_that_nothing_is_stored_leaves_no_page_locked() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    let body = server.body(page).await?;
    let (mut first, mut ana) = server.typist(page, 11).await?;
    let (mut second, mut bob) = server.typist(page, 12).await?;
    first.type_line(&mut ana, "Of Ana")?;
    second.type_line(&mut bob, "Of Bob")?;
    let (theirs, ours) = (batch(&first)?, batch(&second)?);
    let before = end(&server.read(page).await?);
    server.save(&[&theirs]).await?;
    let content = PageContent::new(vec![paragraph("Of nobody")]);
    let new = || {
        let snapshot = zettel_doc::blocks::seed(content.blocks())?;
        let content = content.clone();
        anyhow::Ok(NewBody { snapshot, content })
    };
    let restart = Restart {
        reason: StartOverReason::ManyClients,
        // It is further by now.
        from: before,
    };
    for _ in 0..100 {
        assert_eq!(server.save(&[&ours]).await?, [SaveResult::Conflict]);
        let restarted = server
            .db()
            .start_over(server.writer(), &body, restart, &new()?)
            .await?;
        assert_eq!(restarted, None);
    }
    server.close().await
}

/// A hole would make the page unreadable, and everything after it.
#[tokio::test]
async fn an_entry_whose_predecessor_is_missing_is_not_stored() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    let (mut open, mut tab) = server.typist(page, 11).await?;
    open.type_line(&mut tab, "New")?;
    let batch = batch(&open)?;
    server
        .run(
            "DELETE FROM page_doc_update WHERE page_id = $1 AND seq = 2",
            page,
        )
        .await?;
    assert_eq!(server.save(&[&batch]).await?, [SaveResult::Conflict]);
    assert_eq!(server.log(page).await?, [(1, 1)]);
    server.close().await
}

/// While the room waits for an answer that was lost, the page is settled.
#[tokio::test]
async fn rows_that_a_snapshot_has_by_now_are_still_found() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    let (mut open, mut tab) = server.typist(page, 11).await?;
    open.type_line(&mut tab, "New")?;
    let batch = batch(&open)?;
    server.save(&[&batch]).await?;
    server
        .run(
            "UPDATE page_doc SET snapshot_seq = 3 WHERE page_id = $1",
            page,
        )
        .await?;
    assert_eq!(server.save(&[&batch]).await?, [SaveResult::Saved]);
    // And if they are not among the entries, nothing is written behind the snapshot.
    for clean in [
        "DELETE FROM page_doc_update WHERE page_id = $1 AND seq = 3",
        "DELETE FROM page_doc_update WHERE page_id = $1",
    ] {
        server.run(clean, page).await?;
        assert_eq!(server.save(&[&batch]).await?, [SaveResult::Conflict]);
    }
    assert_eq!(server.log(page).await?, []);
    server.close().await
}

/// Whether somebody has the document of this page locked at this moment. It asks by itself, on a thread of its own, and
/// the runtime of the test does nothing meanwhile: what a transaction left to be done later is not done by then.
fn is_locked(server: &Server, page: PageId) -> Result<bool> {
    let database = server.test_db.pool().connect_options();
    let asked = std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        runtime.block_on(async {
            let mut conn = PgConnection::connect_with(&database).await?;
            let ask = "SELECT 1 FROM page_doc WHERE page_id = $1 FOR NO KEY UPDATE SKIP LOCKED";
            let free: Option<i32> = sqlx::query_scalar(ask)
                .bind(page.0)
                .fetch_optional(&mut conn)
                .await?;
            conn.close().await?;
            anyhow::Ok(free.is_none())
        })
    });
    let asked = asked.join();
    asked.map_err(|_panic| anyhow::anyhow!("the thread panicked"))?
}

/// Or the next save would hear of somebody else who has the page, and there is nobody.
#[tokio::test]
async fn a_save_that_stores_nothing_has_let_go_of_the_page_when_it_answers() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    let (mut open, mut tab) = server.typist(page, 11).await?;
    open.type_line(&mut tab, "New")?;
    let batch = batch(&open)?;
    let taken = "UPDATE page_doc SET snapshot_seq = 3 WHERE page_id = $1";
    server.run(taken, page).await?;
    server
        .run("DELETE FROM page_doc_update WHERE page_id = $1", page)
        .await?;
    assert_eq!(server.save(&[&batch]).await?, [SaveResult::Conflict]);
    assert!(!is_locked(&server, page)?);
    server.close().await
}

#[tokio::test]
async fn a_page_that_is_twice_in_one_save_is_written_once() -> Result<()> {
    let server = Server::start().await?;
    let [(_, one), _, _] = three(&server).await?;
    let saved = server.save(&[&one, &one]).await?;
    assert_eq!(saved, [SaveResult::Saved, SaveResult::Locked]);
    assert_eq!(server.save(&[&one]).await?, [SaveResult::Saved]);
    assert_eq!(server.log(server.pages.restricted).await?, [(1, 1)]);
    server.close().await
}

#[tokio::test]
async fn the_first_update_under_a_client_id_says_whose_it_is() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.restricted;
    let body: BodyRef = server.body(page).await?;
    let (mut open, mut tab) = server.typist(page, u32::MAX).await?;
    open.type_line(&mut tab, "One")?;
    let batch = batch(&open)?;
    let generation = batch.body().generation;
    let owner = || server.db().client_owner(&body, generation, tab.client);
    assert_eq!(owner().await?, None);
    server.save(&[&batch]).await?;
    assert_eq!(owner().await?, Some(server.member()));
    server.close().await
}

/// The room refuses whoever comes with the id of somebody else, so this is a bug if it happens. It is not
/// the fault of whoever typed, and their text is stored.
#[tokio::test]
async fn an_id_keeps_its_owner_and_no_text_is_lost_over_it() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.restricted;
    let (mut open, mut tab) = server.typist(page, 11).await?;
    open.type_line(&mut tab, "One")?;
    server
        .run(
            "INSERT INTO page_doc_client
             SELECT workspace_id, page_id, 1, 11, '00000000-0000-0000-0000-000000000000'
               FROM page_doc WHERE page_id = $1",
            page,
        )
        .await?;
    assert_eq!(server.save(&[&batch(&open)?]).await?, [SaveResult::Saved]);
    let body = server.body(page).await?;
    let owner = server.db().client_owner(&body, FIRST, tab.client).await?;
    assert_eq!(owner.map(|owner| owner.0), Some(Uuid::nil()));
    assert_eq!(server.lines(page).await?, ["One"]);
    server.close().await
}

/// Only the newest server writes, and the ones before it hear so from their first save.
#[tokio::test]
async fn a_server_that_was_replaced_saves_nothing() -> Result<()> {
    let server = Server::start().await?;
    let [(_, one), _, _] = three(&server).await?;
    // Its lock is gone, and it does not know.
    server
        .test_db
        .run(
            "SELECT pg_terminate_backend(pid) FROM pg_locks l JOIN pg_database d ON d.oid = l.database
              WHERE l.locktype = 'advisory' AND d.datname = current_database()",
            &[],
        )
        .await?;
    let newer = start(&server.test_db.url()).await?;
    let refused = server
        .db()
        .save_bodies(server.writer(), std::slice::from_ref(&one));
    let refused = refused.await;
    assert!(matches!(refused, Err(SaveError::Fenced)), "{refused:?}");
    let body = server.body(server.pages.child).await?;
    let refused = server.db().open_body(server.writer(), &body).await;
    assert!(matches!(refused, Err(DbError::Internal(_))), "{refused:?}");
    assert_eq!(server.log(server.pages.restricted).await?, []);
    newer.db.close().await;
    server.close().await
}

fn named(account: UserId, key: u8) -> Receipt {
    let name = EditName {
        account,
        key: [key; 32],
        request: [key; 32],
    };
    Receipt {
        name: Some(name),
        ..Receipt::default()
    }
}

/// A page that the server has changed for a request, and nothing is saved.
async fn edited(server: &Server, page: PageId, receipt: Receipt) -> Result<Arc<Batch>> {
    let (mut open, _tab) = server.typist(page, fresh_client()).await?;
    let plan = Plan::append(vec![paragraph("Added")], drop);
    open.edit_as_server(server.member(), plan.with(Arc::new(receipt)));
    batch(&open)
}

/// An edit that shows a new file has made that file, as far as whoever asked for it can see.
#[tokio::test]
async fn an_edit_that_shows_a_file_says_which_one() -> Result<()> {
    let server = Server::start().await?;
    let file = FileId::generate();
    let receipt = Receipt {
        makes: Some(EditMakes::File(file)),
        ..named(server.member(), 1)
    };
    let shown = edited(&server, server.pages.root, receipt).await?;
    assert_eq!(server.save(&[&shown]).await?, [SaveResult::Saved]);
    let made = "SELECT concat_ws(' ', made_kind, made_id, made_in) FROM done_changes";
    let expected = format!("file {} {}", file.0, server.world.a.id.0);
    assert_eq!(server.test_db.texts(made, &[]).await?, [Some(expected)]);
    server.close().await
}

/// It is what tells a second request that the first one was done, so it must be there exactly if the text is. And text
/// of other people is in the same transaction, which nothing about a name may undo.
#[tokio::test]
async fn how_an_edit_was_named_is_stored_with_its_rows_or_not_at_all() -> Result<()> {
    let server = Server::start().await?;
    let (pages, me) = (&server.pages, server.member());
    let names = async || {
        let names = "SELECT get_byte(key_sha256, 0)::text FROM done_changes ORDER BY 1";
        let names = server.test_db.texts(names, &[]).await?;
        anyhow::Ok(names.into_iter().flatten().collect::<Vec<_>>())
    };
    let one = edited(&server, pages.root, named(me, 1)).await?;
    let two = edited(&server, pages.child, named(me, 2)).await?;
    // Somebody else was faster on the second page.
    server.write(pages.child, &["Faster"]).await?;
    let saved = server.save(&[&one, &two]).await?;
    assert_eq!(saved, [SaveResult::Saved, SaveResult::Conflict]);
    assert_eq!(names().await?, ["1"]);
    // The answer was lost, and it goes again. Meanwhile the name has had its day.
    server.test_db.run("DELETE FROM done_changes", &[]).await?;
    assert_eq!(server.save(&[&one]).await?, [SaveResult::Saved]);
    assert_eq!(names().await?, [""; 0]);

    // The same name again, and one of an account that is not there.
    let gone = UserId::generate();
    let again = edited(&server, pages.root, named(me, 3)).await?;
    assert_eq!(server.save(&[&again]).await?, [SaveResult::Saved]);
    let same = edited(&server, pages.restricted, named(me, 3)).await?;
    let nobody = edited(&server, pages.extended, named(gone, 4)).await?;
    let saved = server.save(&[&same, &nobody]).await?;
    assert_eq!(saved, [SaveResult::Saved; 2]);
    assert_eq!(names().await?, ["3"]);
    assert_eq!(server.lines(pages.restricted).await?, ["Added"]);
    server.close().await
}
