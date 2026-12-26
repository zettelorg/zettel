//! Bytes in and out of the store.

use std::time::Duration;

use anyhow::{Context as _, Result};
use bytes::Bytes;
use futures_util::future::join_all;
use futures_util::{StreamExt as _, stream};
use zettel_db::DbError;
use zettel_db::files::{ByteRange, CHUNK_BYTES, PutError};

use super::support::{
    Stage, content, name, put, read, stored, with_connections, with_one_connection,
};
use crate::support::eventually;

#[tokio::test]
async fn bytes_come_out_as_they_went_in() -> Result<()> {
    let stage = Stage::new().await?;
    let (c, page) = (CHUNK_BYTES, stage.pages.root);
    for size in [0, 1, c - 1, c, c + 1, 2 * c, 40 * 1024 * 1024 + 7] {
        let content = content(size);
        let upload = stage.begin(&stage.member, page, size as u64).await?;
        let blob = upload.blob();
        put(blob, &content).await?;
        assert!(read(blob, 0..size).await? == content, "{size}");
    }
    stage.close().await
}

#[tokio::test]
async fn a_part_can_be_read_wherever_it_begins_and_ends() -> Result<()> {
    let stage = Stage::new().await?;
    let c = CHUNK_BYTES;
    let content = content(3 * c + 10);
    let size = content.len();
    let upload = stage
        .begin(&stage.member, stage.pages.root, size as u64)
        .await?;
    put(upload.blob(), &content).await?;
    let edges = [
        0,
        1,
        c - 1,
        c,
        c + 1,
        2 * c,
        3 * c - 1,
        3 * c,
        size - 1,
        size,
    ];
    for (index, start) in edges.into_iter().enumerate() {
        for end in edges.into_iter().skip(index) {
            let part = read(upload.blob(), start..end).await?;
            assert!(content.get(start..end) == Some(&part[..]), "{start}..{end}");
        }
    }
    stage.close().await
}

#[tokio::test]
async fn a_slow_reader_holds_no_connection() -> Result<()> {
    let stage = Stage::new().await?;
    let content = content(5 * CHUNK_BYTES);
    let file = stage
        .send(&stage.member, stage.pages.root, &content)
        .await?;
    let db = with_one_connection(&stage).await?;
    let level = zettel_api::AccessLevel::View;
    let page = db
        .page_access(&stage.member, stage.pages.root, level)
        .await?;
    let blob = db.file_on_page(&page, file.id).await?.blob;
    let (start, end) = (0, content.len() as u64);
    let mut downloads: Vec<_> = (0..2)
        .map(|_| {
            (
                blob.store().read(&blob, ByteRange { start, end }),
                Vec::new(),
            )
        })
        .collect();
    for _ in 0..5 {
        for (download, got) in &mut downloads {
            got.extend(download.next().await.context("it is over")??);
            // Nobody asks for more now, and the next chunk may be on its way.
            db.ping().await?;
        }
    }
    for (download, got) in &mut downloads {
        assert!(download.next().await.is_none());
        assert!(*got == content);
    }
    db.close().await;
    stage.close().await
}

#[tokio::test]
async fn a_slow_sender_holds_no_connection() -> Result<()> {
    let stage = Stage::new().await?;
    let db = with_one_connection(&stage).await?;
    let level = zettel_api::AccessLevel::Edit;
    let page = db
        .page_access(&stage.member, stage.pages.root, level)
        .await?;
    let upload = db
        .begin_upload(&page, name("slow")?, 3 * CHUNK_BYTES as u64)
        .await?;
    let first = stream::iter([Ok::<_, DbError>(Bytes::from(content(CHUNK_BYTES)))]);
    let blob = upload.blob();
    let sent = blob.store().put(blob, first.chain(stream::pending()));
    let others = async {
        let is_there = "SELECT 'here' FROM blob_chunks WHERE seq = 0 AND octet_length(data) > 9999";
        while stage.test_db.texts(is_there, &[]).await?.is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        db.ping().await?;
        anyhow::Ok(())
    };
    tokio::select! {
        _ = sent => anyhow::bail!("it never ends"),
        done = others => done?,
    }
    drop(upload);
    db.close().await;
    stage.close().await
}

/// The disk is slow, and many people send and read files.
#[tokio::test]
async fn files_leave_connections_for_everything_else() -> Result<()> {
    let stage = Stage::new().await?;
    let content = content(CHUNK_BYTES);
    let file = stage
        .send(&stage.member, stage.pages.root, &content)
        .await?;
    let db = with_connections(&stage, 10).await?.0;
    let level = zettel_api::AccessLevel::View;
    let page = db
        .page_access(&stage.member, stage.pages.root, level)
        .await?;
    let blob = &db.file_on_page(&page, file.id).await?.blob;
    let mut held = stage.test_db.pool().begin().await?;
    sqlx::query("LOCK TABLE blob_chunks IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *held)
        .await?;
    let reading = join_all((0..30).map(|_| read(blob, 0..CHUNK_BYTES)));
    let others = async {
        let waiting = "SELECT pid::text FROM pg_locks WHERE NOT granted
                        AND relation = 'blob_chunks'::regclass";
        eventually(async || Ok(stage.test_db.texts(waiting, &[]).await?.len() >= 8)).await?;
        for _ in 0..10 {
            db.ping().await?;
        }
        held.rollback().await?;
        anyhow::Ok(())
    };
    let (read, others) = tokio::join!(reading, others);
    others?;
    assert!(
        read.into_iter()
            .all(|read| read.is_ok_and(|read| read == content))
    );
    db.close().await;
    stage.close().await
}

#[tokio::test]
async fn whoever_stops_sending_is_named_and_not_the_store() -> Result<()> {
    let stage = Stage::new().await?;
    let upload = stage.begin(&stage.member, stage.pages.root, 1000).await?;
    let blob = upload.blob();
    let broken = [Ok(Bytes::from(content(CHUNK_BYTES))), Err("gone")];
    let failed = blob.store().put(blob, stream::iter(broken)).await;
    assert!(
        matches!(failed, Err(PutError::Source("gone"))),
        "{failed:?}"
    );
    // What came before it is complete.
    assert!(read(blob, 0..CHUNK_BYTES).await? == content(CHUNK_BYTES));
    stage.close().await
}

/// Reading finds a chunk by its number, so a short one in the middle would move all that follows.
#[tokio::test]
async fn a_short_piece_can_only_be_the_last() -> Result<()> {
    let stage = Stage::new().await?;
    let upload = stage.begin(&stage.member, stage.pages.root, 1000).await?;
    let blob = upload.blob();
    let pieces = [5, 5].map(|size| Ok::<_, DbError>(Bytes::from(content(size))));
    let failed = blob.store().put(blob, stream::iter(pieces)).await;
    assert!(matches!(failed, Err(PutError::Store(_))), "{failed:?}");
    stage.close().await
}

#[tokio::test]
async fn a_download_fails_when_a_chunk_is_missing_or_short() -> Result<()> {
    let stage = Stage::new().await?;
    let content = content(3 * CHUNK_BYTES);
    let size = content.len();
    let upload = stage
        .begin(&stage.member, stage.pages.root, size as u64)
        .await?;
    put(upload.blob(), &content).await?;
    for damage in [
        "UPDATE blob_chunks SET data = substring(data FROM 2) WHERE seq = 1",
        "DELETE FROM blob_chunks WHERE seq = 1",
    ] {
        stage.test_db.run(damage, &[]).await?;
        let read = read(upload.blob(), 0..size).await;
        assert!(matches!(read, Err(DbError::Internal(_))), "{damage}");
        // Nor does it become a file.
    }
    let finished = stage.db.finish_upload(upload, stored(&content)).await;
    assert!(
        matches!(finished, Err(DbError::Internal(_))),
        "{finished:?}"
    );
    stage.close().await
}

/// The connection is used again, for what must be on the disk before anybody is told that it is saved.
#[tokio::test]
async fn an_upload_does_not_make_later_commits_unsafe() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pool) = with_connections(&stage, 1).await?;
    // As on a server. The one of the tests does without.
    sqlx::query("SET synchronous_commit = on")
        .execute(&pool)
        .await?;
    let level = zettel_api::AccessLevel::Edit;
    let page = db
        .page_access(&stage.member, stage.pages.root, level)
        .await?;
    let upload = db.begin_upload(&page, name("x")?, 1).await?;
    put(upload.blob(), b"x").await?;
    let commits: String = sqlx::query_scalar("SHOW synchronous_commit")
        .fetch_one(&pool)
        .await?;
    assert_eq!(commits, "on");
    drop(upload);
    db.close().await;
    stage.close().await
}

/// Nothing ties a chunk to its blob, so one that comes late would stay for ever.
#[tokio::test]
async fn nothing_is_stored_for_an_upload_that_is_gone() -> Result<()> {
    let stage = Stage::new().await?;
    let upload = stage.begin(&stage.member, stage.pages.root, 1).await?;
    stage
        .test_db
        .run("DELETE FROM blobs WHERE state = 'uploading'", &[])
        .await?;
    let late = put(upload.blob(), b"x").await;
    assert_eq!(
        crate::support::refusal(late)?,
        zettel_db::Refusal::UPLOAD_ENDED
    );
    assert_eq!(stage.chunks().await?, 0);
    stage.close().await
}
