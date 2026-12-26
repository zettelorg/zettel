//! Reading a body whole, and finding out that it is not.

use anyhow::{Context as _, Result};
use zettel_api::PageId;
use zettel_collab::{LogSeq, SettledSoFar};
use zettel_db::body::{
    Beginning, Damage, NewBody, NewRevision, NewSnapshot, Opened, PageContent, Projection,
    Recovery, RevisionCause,
};
use zettel_doc::blocks::seed;
use zettel_doc::engine::{ClientId, DocEngine as _};
use zettel_test_support::fixtures::paragraph;
use zettel_test_support::open_page::{lines, load};

use super::support::{FIRST, Server, end};

async fn damage_of(server: &Server, page: PageId) -> Result<Option<Damage>> {
    let body = server.body(page).await?;
    Ok(match server.db().open_body(server.writer(), &body).await? {
        Opened::Damaged(damaged) => Some(damaged.damage),
        Opened::Body(_) | Opened::Gone => None,
    })
}

/// The column of the row, as text.
async fn stored(server: &Server, sql: &'static str, page: PageId) -> Result<Option<String>> {
    let rows = server.test_db.texts(sql, &[&page.0.to_string()]).await?;
    rows.into_iter().next().context("no row")
}

const DAMAGE: &str = "SELECT damage FROM page_doc WHERE page_id = $1::uuid";

#[tokio::test]
async fn a_page_that_nobody_has_edited_is_empty_and_gets_one_row() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.restricted;
    let body = server.body(page).await?;
    // Reading writes nothing.
    let read = server.read(page).await?;
    assert_eq!((read.last.seq, read.content.log.len()), (LogSeq::START, 0));
    let rows = "SELECT count(*)::text FROM page_doc WHERE page_id = $1::uuid";
    assert_eq!(stored(&server, rows, page).await?.as_deref(), Some("0"));

    let (db, writer) = (server.db(), server.writer());
    let (one, two) = tokio::join!(db.open_body(writer, &body), db.open_body(writer, &body));
    let (one, two) = (super::support::whole(one?)?, super::support::whole(two?)?);
    assert_eq!(stored(&server, rows, page).await?.as_deref(), Some("1"));
    assert_eq!(one.last, two.last);
    assert_eq!(one.writer, writer.epoch());
    assert!(lines(&one.content)?.is_empty());
    // Whoever has read the page before it was first opened has still the newest version.
    assert_eq!(one.last, read.last);
    assert_eq!(end(&server.read(page).await?), end(&read));
    server.close().await
}

#[tokio::test]
async fn a_page_that_was_deleted_is_gone() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.restricted;
    let body = server.body(page).await?;
    // With its access list, which goes with it.
    server.run("DELETE FROM pages WHERE id = $1", page).await?;
    let opened = server.db().open_body(server.writer(), &body).await?;
    assert!(matches!(opened, Opened::Gone), "{opened:?}");
    let read = server.db().read_body(&body).await?;
    assert!(matches!(read, Opened::Gone), "{read:?}");
    server.close().await
}

#[tokio::test]
async fn a_page_opens_with_its_snapshot_and_the_entries_after_it() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    let read = server.read(page).await?;
    let through = read.last;
    let snapshot = load(&read.content, ClientId::random())?.encode_snapshot()?;
    let new = NewSnapshot {
        generation: read.body.generation,
        replaces: LogSeq::START,
        through,
        snapshot,
    };
    let body = server.body(page).await?;
    let stored = server.db().store_snapshot(server.writer(), &body, &new);
    assert!(stored.await?);
    server.write(page, &["The third line"]).await?;

    let opened = server.read_for_room(page).await?;
    assert_eq!(opened.content.log.len(), 1);
    assert_eq!(opened.last.seq, LogSeq::new(3));
    assert_eq!(opened.last.writer, server.writer().epoch());
    let expected = ["The third line", "The first line", "The second line"];
    assert_eq!(lines(&opened.content)?, expected);
    server.close().await
}

/// Whoever opens a page can find out first whether there is room for it.
#[tokio::test]
async fn the_size_of_a_page_is_that_of_what_is_read() -> Result<()> {
    let server = Server::start().await?;
    let expect_size = async |page: PageId| -> Result<usize> {
        let read = server.read(page).await?.content;
        let log = read.log.iter().map(|entry| entry.as_bytes().len());
        let bytes = read.snapshot.map_or(0, |bytes| bytes.len()) + log.sum::<usize>();
        let body = server.body(page).await?;
        assert_eq!(server.db().body_bytes(&body).await?, bytes);
        Ok(bytes)
    };
    let page = server.pages.child;
    let log_only = expect_size(page).await?;
    let read = server.read(page).await?;
    let new = NewSnapshot {
        generation: read.body.generation,
        replaces: LogSeq::START,
        through: read.last,
        snapshot: load(&read.content, ClientId::random())?.encode_snapshot()?,
    };
    let body = server.body(page).await?;
    let stored = server.db().store_snapshot(server.writer(), &body, &new);
    assert!(stored.await?);
    let snapshot_only = expect_size(page).await?;
    server.write(page, &["The third line"]).await?;
    assert!(expect_size(page).await? > snapshot_only);
    assert!(log_only > 0 && snapshot_only > 0);
    assert_eq!(expect_size(server.pages.restricted).await?, 0);
    server.close().await
}

/// A snapshot is stored between the two reads, and the rows that it holds are cleaned away. The old snapshot
/// without them would have a hole.
#[tokio::test]
async fn a_page_is_read_as_it_was_at_one_moment() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    let body = server.body(page).await?;
    // The log cannot be read for now.
    let mut other = server.test_db.pool().begin().await?;
    sqlx::query("LOCK TABLE page_doc_update IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *other)
        .await?;
    let changing = async {
        server.until_somebody_waits().await?;
        for sql in [
            "UPDATE page_doc SET snapshot_seq = 1 WHERE page_id = $1",
            "DELETE FROM page_doc_update WHERE page_id = $1 AND seq = 1",
        ] {
            sqlx::query(sql).bind(page.0).execute(&mut *other).await?;
        }
        anyhow::Ok(other.commit().await?)
    };
    let (read, changed) = tokio::join!(server.db().read_body(&body), changing);
    changed?;
    let read = super::support::whole(read?)?;
    assert_eq!(read.content.log.len(), 2);
    assert_eq!(lines(&read.content)?, ["The first line", "The second line"]);
    server.close().await
}

/// A room has to know what was made from the page, or it would settle it again.
#[tokio::test]
async fn a_room_hears_what_was_settled_and_which_text_has_to_go_back() -> Result<()> {
    let server = Server::start().await?;
    let nothing = SettledSoFar {
        projected: LogSeq::START,
        revised: None,
    };
    let logged = server.read_for_room(server.pages.child).await?;
    assert_eq!(logged.settled, nothing);
    assert!(logged.notes.is_empty());

    let settled = server.read_for_room(server.pages.extended).await?.settled;
    assert_eq!(settled.projected, LogSeq::new(1));
    let (revised, age) = settled.revised.context("a revision")?;
    assert_eq!(revised, LogSeq::new(1));
    assert!(age.as_secs() < 60, "{age:?}");

    // The clock was set back since: it is new, and not younger than nothing.
    server
        .run(
            "UPDATE page_revision SET created_at = now() + interval '1 day' WHERE page_id = $1",
            server.pages.extended,
        )
        .await?;
    let settled = server.read_for_room(server.pages.extended).await?.settled;
    assert_eq!(settled.revised.context("a revision")?.1.as_secs(), 0);
    // Another version of the code has made the projection.
    server
        .run(
            "UPDATE page_projection SET projector_version = 0 WHERE page_id = $1",
            server.pages.extended,
        )
        .await?;
    let settled = server.read_for_room(server.pages.extended).await?.settled;
    assert_eq!(settled.projected, LogSeq::START);

    let notes = server.read_for_room(server.pages.shared).await?.notes;
    let texts: Vec<_> = notes.iter().map(|note| note.text.text.as_str()).collect();
    assert_eq!(texts, ["Absent: nobody"]);
    server.close().await
}

#[tokio::test]
async fn a_body_that_is_not_whole_is_found_out_and_stays_as_it_is() -> Result<()> {
    let server = Server::start().await?;
    let pages = &server.pages;
    for (sql, page, damage) in [
        (
            "DELETE FROM page_doc_update WHERE page_id = $1 AND seq = 1",
            pages.child,
            Damage::Gap,
        ),
        (
            "UPDATE page_doc SET schema_version = 1000 WHERE page_id = $1",
            pages.shared,
            Damage::Schema,
        ),
    ] {
        server.run(sql, page).await?;
        let body = server.body(page).await?;
        let read = server.db().read_body(&body).await?;
        assert!(
            matches!(&read, Opened::Damaged(found) if found.damage == damage),
            "{read:?}"
        );
        assert_eq!(
            stored(&server, DAMAGE, page).await?,
            None,
            "reading stores nothing"
        );
        assert_eq!(damage_of(&server, page).await?, Some(damage));
        let word = stored(&server, DAMAGE, page).await?;
        assert_eq!(word.as_deref(), Some(damage.as_str()));
        // It stays so until somebody recovers the page, also if the fault goes away.
        assert_eq!(damage_of(&server, page).await?, Some(damage));
    }
    assert_eq!(
        server.log(pages.child).await?,
        [(1, 2)],
        "nothing is deleted"
    );
    server.close().await
}

/// Postgres writes the hash itself, so the test has to put another in its place.
#[tokio::test]
async fn a_snapshot_with_another_hash_is_damaged() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.extended;
    for sql in [
        "ALTER TABLE page_doc ALTER COLUMN snapshot_sha256 DROP EXPRESSION",
        "UPDATE page_doc SET snapshot = set_byte(snapshot, 1, 255 - get_byte(snapshot, 1))",
    ] {
        sqlx::query(sql).execute(server.test_db.pool()).await?;
    }
    assert_eq!(damage_of(&server, page).await?, Some(Damage::Checksum));
    server.close().await
}

/// The last entries are gone, which leaves no hole. But the projection was made from them.
#[tokio::test]
async fn entries_that_are_missing_at_the_end_are_noticed() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    let body = server.body(page).await?;
    let read = server.read(page).await?;
    let revision = NewRevision {
        at: end(&read),
        cause: RevisionCause::Auto,
        content: PageContent::new(vec![paragraph("The first line")]),
    };
    server
        .db()
        .capture_revision(server.writer(), &body, &revision)
        .await?;
    assert_eq!(damage_of(&server, page).await?, None);
    server
        .run(
            "DELETE FROM page_doc_update WHERE page_id = $1 AND seq = 2",
            page,
        )
        .await?;
    assert_eq!(damage_of(&server, page).await?, Some(Damage::Gap));
    server.close().await
}

/// The same if nothing but the projection knows of them.
#[tokio::test]
async fn an_entry_that_only_the_projection_knows_is_missed() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    server.write(page, &["Told saved"]).await?;
    let body = server.body(page).await?;
    let projection = Projection {
        at: end(&server.read(page).await?),
        content: PageContent::new(vec![paragraph("Told saved")]),
    };
    let stored = server
        .db()
        .store_projection(server.writer(), &body, &projection);
    assert!(stored.await?);
    server
        .run(
            "DELETE FROM page_doc_update WHERE page_id = $1 AND seq = 3",
            page,
        )
        .await?;
    assert_eq!(damage_of(&server, page).await?, Some(Damage::Gap));
    server.close().await
}

/// It is deleted for good while somebody opens it for the first time, and gets its row.
#[tokio::test]
async fn a_page_that_goes_while_it_is_opened_is_gone() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.restricted;
    let body = server.body(page).await?;
    let mut other = server.test_db.pool().begin().await?;
    sqlx::query("DELETE FROM pages WHERE id = $1")
        .bind(page.0)
        .execute(&mut *other)
        .await?;
    let deleted = async {
        server.until_somebody_waits().await?;
        anyhow::Ok(other.commit().await?)
    };
    let (opened, deleted) = tokio::join!(server.db().open_body(server.writer(), &body), deleted);
    deleted?;
    let opened = opened?;
    assert!(matches!(opened, Opened::Gone), "{opened:?}");
    server.close().await
}

/// A part of the snapshot is missing on the disk. Postgres then answers with an error, and the page has to
/// be recoverable all the same.
#[tokio::test]
async fn a_snapshot_that_postgres_cannot_read_is_damaged_and_can_be_replaced() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.extended;
    let pool = server.test_db.pool();
    sqlx::query(
        "UPDATE page_doc SET snapshot = (SELECT string_agg(sha256(n::text::bytea), '')
                                           FROM generate_series(1, 1000) n) WHERE page_id = $1",
    )
    .bind(page.0)
    .execute(pool)
    .await?;
    sqlx::raw_sql(
        "CREATE EXTENSION pg_surgery;
         DO $$ DECLARE toast REGCLASS; ids TID[]; BEGIN
           SELECT reltoastrelid::regclass INTO toast FROM pg_class WHERE relname = 'page_doc';
           EXECUTE format('SELECT array_agg(ctid) FROM (SELECT ctid FROM %s WHERE chunk_seq = 1) c', toast)
              INTO ids;
           PERFORM heap_force_kill(toast, ids);
         END $$",
    )
    .execute(pool)
    .await?;
    assert_eq!(damage_of(&server, page).await?, Some(Damage::Checksum));

    let content = vec![paragraph("Recovered")];
    let new = NewBody {
        snapshot: seed(&content)?,
        content: PageContent::new(content),
    };
    let recovery = Recovery {
        damaged: FIRST,
        with: Beginning::Empty,
        kept: None,
    };
    let at = server
        .db()
        .recover_body(server.writer(), &server.scope, page, &recovery, &new)
        .await?;
    assert_eq!(at.context("not recovered")?.generation.get(), 2);
    assert_eq!(server.lines(page).await?, ["Recovered"]);
    server.close().await
}

/// The lock that waits for the last save of a page ends before the page is there. Otherwise the first save, on
/// another connection, could still find the page locked, and would be tried again after a pause.
#[tokio::test]
async fn a_page_that_has_just_been_opened_can_be_saved() -> Result<()> {
    let server = Server::start().await?;
    let pages = &server.pages;
    let typed = [pages.root, pages.child, pages.restricted, pages.extended].map(async |page| {
        for _ in 0..150 {
            server.write(page, &["typed at once"]).await?;
        }
        anyhow::Ok(())
    });
    futures_util::future::try_join_all(typed).await?;
    server.close().await
}
