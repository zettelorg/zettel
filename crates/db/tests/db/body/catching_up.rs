//! The log for somebody who comes back.

use anyhow::Result;
use uuid::Uuid;
use zettel_api::BodyPoint;
use zettel_collab::{CatchUp, Generation, History, LogSeq};
use zettel_db::body::LogPage;

use super::support::{FIRST, Server, point};

async fn view(server: &Server, point: BodyPoint) -> Result<Option<CatchUp>> {
    let body = server.body(server.pages.child).await?;
    let view = server.db().log_view(&body, &point).await?;
    Ok(view.map(|view| view.catch_up(Some(point))))
}

/// The point of the same entry, or of another one.
fn at(point: BodyPoint, generation: u32, seq: u32) -> BodyPoint {
    let (_, _, writer) = point.parts();
    BodyPoint::new(generation, seq, writer)
}

/// `child` has two entries. Whoever returns is somewhere among them, or was, or never can have been.
#[tokio::test]
async fn a_point_is_known_or_not() -> Result<()> {
    let server = Server::start().await?;
    let last = point(&server.read(server.pages.child).await?);
    let known = |seq| Some(CatchUp::After(LogSeq::new(seq)));
    let document = |history| Some(CatchUp::Document(history));
    assert_eq!(view(&server, last).await?, known(2));
    assert_eq!(view(&server, at(last, 1, 1)).await?, known(1));
    let forgotten = BodyPoint::new(1, 2, Uuid::now_v7());
    assert_eq!(view(&server, forgotten).await?, document(History::Restored));
    assert_eq!(
        view(&server, at(last, 1, 3)).await?,
        document(History::Restored)
    );
    assert_eq!(
        view(&server, at(last, 2, 1)).await?,
        Some(CatchUp::OtherGeneration)
    );

    // Exactly at the end of the snapshot, whose rows have been cleaned away.
    server
        .run(
            "UPDATE page_doc SET snapshot_seq = 2, snapshot_writer = u.writer
               FROM page_doc_update u WHERE page_doc.page_id = $1 AND u.page_id = $1 AND u.seq = 2",
            server.pages.child,
        )
        .await?;
    server
        .run(
            "DELETE FROM page_doc_update WHERE page_id = $1",
            server.pages.child,
        )
        .await?;
    assert_eq!(view(&server, last).await?, known(2));
    assert_eq!(
        view(&server, at(last, 1, 1)).await?,
        document(History::NotKnown)
    );
    assert_eq!(view(&server, forgotten).await?, document(History::Restored));
    assert_eq!(
        view(&server, at(last, 1, 3)).await?,
        document(History::Restored)
    );
    server.close().await
}

/// The entry of the point is there, and one of those after it is not.
#[tokio::test]
async fn a_hole_after_the_point_needs_the_document() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    server.write(page, &["The third line"]).await?;
    let last = point(&server.read(page).await?);
    let first: Uuid =
        sqlx::query_scalar("SELECT writer FROM page_doc_update WHERE page_id = $1 AND seq = 1")
            .bind(page.0)
            .fetch_one(server.test_db.pool())
            .await?;
    let first = BodyPoint::new(1, 1, first);
    assert_eq!(
        view(&server, first).await?,
        Some(CatchUp::After(LogSeq::new(1)))
    );
    server
        .run(
            "DELETE FROM page_doc_update WHERE page_id = $1 AND seq = 2",
            page,
        )
        .await?;
    let not_known = Some(CatchUp::Document(History::NotKnown));
    assert_eq!(view(&server, first).await?, not_known);
    assert_eq!(
        view(&server, last).await?,
        Some(CatchUp::After(LogSeq::new(3)))
    );
    server.close().await
}

#[tokio::test]
async fn a_page_that_was_never_opened_has_no_log() -> Result<()> {
    let server = Server::start().await?;
    let body = server.body(server.pages.restricted).await?;
    let point = BodyPoint::new(1, 0, Uuid::now_v7());
    assert_eq!(server.db().log_view(&body, &point).await?, None);
    server.close().await
}

#[tokio::test]
async fn the_log_is_read_in_parts_without_a_gap() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.restricted;
    let body = server.body(page).await?;
    drop(server.open(page).await?);
    // Entry n is n bytes long, or 400 KiB for the last three.
    server
        .run(
            "INSERT INTO page_doc_update (workspace_id, page_id, generation, seq, data, writer)
             SELECT workspace_id, page_id, 1, n,
                    decode(repeat('ab', CASE WHEN n > 1500 THEN 409600 ELSE n::int % 50 END), 'hex'),
                    snapshot_writer
               FROM page_doc, generate_series(1, 1503) n WHERE page_id = $1",
            page,
        )
        .await?;
    let after = |seq| server.db().log_after(&body, FIRST, LogSeq::new(seq));
    let mut parts = Vec::new();
    let mut seq = 0;
    loop {
        match after(seq).await? {
            LogPage::Entries { updates, last } => {
                let got = u32::try_from(updates.len())?;
                assert_eq!(last.seq.get(), seq + got);
                seq = last.seq.get();
                parts.push(got);
            }
            LogPage::End => break,
            LogPage::Hole => anyhow::bail!("a hole after {seq}"),
        }
    }
    // 1,000 rows at most; then all that begin within 1 MiB.
    assert_eq!(parts, [1000, 503]);
    assert_eq!(after(1503).await?, LogPage::End);
    server.close().await
}

/// Entries were cleaned away between two parts of a replay.
#[tokio::test]
async fn a_replay_ends_where_the_next_entry_is_gone() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    server.write(page, &["The third line"]).await?;
    let body = server.body(page).await?;
    let after = |generation, seq| {
        let (db, seq) = (server.db(), LogSeq::new(seq));
        db.log_after(&body, generation, seq)
    };
    assert!(matches!(after(FIRST, 1).await?, LogPage::Entries { .. }));
    server
        .run(
            "DELETE FROM page_doc_update WHERE page_id = $1 AND seq = 2",
            page,
        )
        .await?;
    assert_eq!(after(FIRST, 1).await?, LogPage::Hole);
    assert!(matches!(after(FIRST, 2).await?, LogPage::Entries { .. }));
    // All of it is in a snapshot, and none of it here.
    server
        .run("DELETE FROM page_doc_update WHERE page_id = $1", page)
        .await?;
    server
        .run(
            "UPDATE page_doc SET snapshot_seq = 3 WHERE page_id = $1",
            page,
        )
        .await?;
    assert_eq!(after(FIRST, 1).await?, LogPage::Hole);
    assert_eq!(after(FIRST, 3).await?, LogPage::End);
    // The page has another document by now, or is gone.
    assert_eq!(after(Generation::new(2), 0).await?, LogPage::Hole);
    server
        .run("DELETE FROM page_doc WHERE page_id = $1", page)
        .await?;
    assert_eq!(after(FIRST, 3).await?, LogPage::Hole);
    server.close().await
}
