//! Looking through all files for those whose bytes are damaged.

use anyhow::{Context as _, Result};
use zettel_db::Walk;
use zettel_db::files::{BlobDamage, BlobState, CHUNK_BYTES, FilePlace, KeptBlob};

use super::support::{Stage, content, put};

/// All bytes that are kept, asked for one by one.
async fn kept(stage: &Stage) -> Result<Vec<KeptBlob>> {
    let mut walk = Walk::through_all();
    let mut found = Vec::new();
    loop {
        let part = stage.db.next_blobs(&mut walk, 1).await?;
        if part.is_empty() {
            return Ok(found);
        }
        found.extend(part);
    }
}

async fn of_size(stage: &Stage, size: usize) -> Result<KeptBlob> {
    let mut kept = kept(stage).await?.into_iter();
    let found = kept.find(|kept| kept.size == size as u64);
    found.context("no file of this size")
}

#[tokio::test]
async fn files_of_every_size_are_whole_and_uploads_are_left_out() -> Result<()> {
    let stage = Stage::new().await?;
    let c = CHUNK_BYTES;
    let sizes = [0, 1, c - 1, c, c + 1, 3 * c];
    for size in sizes {
        let page = stage.pages.root;
        stage.send(&stage.member, page, &content(size)).await?;
    }
    // Somebody is sending this one, and has got half way.
    let upload = stage.begin(&stage.member, stage.pages.root, 2 * c as u64);
    let upload = upload.await?;
    put(upload.blob(), &content(c)).await?;

    let kept = kept(&stage).await?;
    // And the one of the fixtures.
    assert_eq!(kept.len(), sizes.len() + 1);
    for blob in &kept {
        assert_eq!(stage.db.inspect_blob(blob).await?, BlobState::Whole);
    }
    let totals = stage.db.totals(Walk::through_all()).await?;
    assert_eq!((totals.files, totals.uploads), (7, 1));
    let bytes: usize = sizes.iter().sum::<usize>() + stage.bodies.file_content.len();
    assert_eq!(totals.file_bytes, bytes as u64);
    drop(upload);
    stage.close().await
}

#[tokio::test]
async fn bytes_that_are_missing_or_changed_are_noticed_and_have_a_place() -> Result<()> {
    let stage = Stage::new().await?;
    let size = 2 * CHUNK_BYTES + 100;
    let page = stage.pages.root;
    let file = stage.send(&stage.member, page, &content(size)).await?;
    let blob = of_size(&stage, size).await?;
    let place = FilePlace {
        page,
        file: file.id,
    };
    assert_eq!(stage.db.places_of(&blob.blob).await?, [place]);
    for (change, damage) in [
        (
            "DELETE FROM blob_chunks c USING blobs b WHERE b.id = c.blob_id AND size_bytes = $1::bigint AND seq = 1",
            BlobDamage::Size,
        ),
        (
            "DELETE FROM blob_chunks c USING blobs b WHERE b.id = c.blob_id AND size_bytes = $1::bigint AND seq = 2",
            BlobDamage::Size,
        ),
        // As large as before in all, and cut in other places.
        (
            "UPDATE blob_chunks c SET data = CASE seq WHEN 0 THEN substring(data FROM 2) ELSE data || '\\x00' END
               FROM blobs b WHERE b.id = c.blob_id AND size_bytes = $1::bigint AND seq <> 1",
            BlobDamage::Size,
        ),
        (
            "UPDATE blob_chunks c SET data = set_byte(data, 100, 255 - get_byte(data, 100))
               FROM blobs b WHERE b.id = c.blob_id AND size_bytes = $1::bigint AND seq = 1",
            BlobDamage::Content,
        ),
    ] {
        let saved = "CREATE TABLE saved AS SELECT * FROM blob_chunks";
        stage.test_db.run(saved, &[]).await?;
        let changed = stage.test_db.run(change, &[&size.to_string()]).await?;
        assert!(changed > 0, "{change}");
        let found = stage.db.inspect_blob(&blob).await?;
        assert_eq!(found, BlobState::Damaged(damage), "{change}");
        for sql in [
            "DELETE FROM blob_chunks",
            "INSERT INTO blob_chunks SELECT * FROM saved",
            "DROP TABLE saved",
        ] {
            stage.test_db.run(sql, &[]).await?;
        }
        assert_eq!(stage.db.inspect_blob(&blob).await?, BlobState::Whole);
    }
    stage.close().await
}

/// Its file is deleted while the bytes are read.
#[tokio::test]
async fn bytes_that_nobody_needs_any_more_are_not_damaged() -> Result<()> {
    let stage = Stage::new().await?;
    let blob = kept(&stage).await?.pop().context("no file")?;
    for sql in ["DELETE FROM files", "DELETE FROM blobs"] {
        stage.test_db.run(sql, &[]).await?;
    }
    stage.db.delete_dropped_chunks().await?;
    assert_eq!(stage.db.inspect_blob(&blob).await?, BlobState::Gone);
    stage.close().await
}

/// A part of a chunk is missing on the disk. Postgres then answers with an error.
#[tokio::test]
async fn bytes_that_postgres_cannot_read_are_damaged() -> Result<()> {
    let stage = Stage::new().await?;
    let size = CHUNK_BYTES;
    stage
        .send(&stage.member, stage.pages.root, &content(size))
        .await?;
    let blob = of_size(&stage, size).await?;
    sqlx::raw_sql(
        "CREATE EXTENSION pg_surgery;
         DO $$ DECLARE toast REGCLASS; ids TID[]; BEGIN
           SELECT reltoastrelid::regclass INTO toast FROM pg_class WHERE relname = 'blob_chunks';
           EXECUTE format('SELECT array_agg(ctid) FROM (SELECT ctid FROM %s WHERE chunk_seq = 1) c', toast)
              INTO ids;
           PERFORM heap_force_kill(toast, ids);
         END $$",
    )
    .execute(stage.test_db.pool())
    .await?;
    let found = stage.db.inspect_blob(&blob).await?;
    assert_eq!(found, BlobState::Damaged(BlobDamage::Unreadable));
    stage.close().await
}
