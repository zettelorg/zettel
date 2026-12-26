//! What becomes of uploads that broke off.

use std::time::Duration;

use anyhow::Result;
use zettel_api::AccessLevel;
use zettel_db::DbError;
use zettel_db::files::{DEAD_AFTER, Upload};

use super::support::{Stage, content, name, put, stored, with_one_connection};
use crate::support::eventually;

/// An upload that has come but for its end.
async fn begun(stage: &Stage, size: usize) -> Result<Upload> {
    let upload = stage
        .begin(&stage.member, stage.pages.root, size as u64)
        .await?;
    put(upload.blob(), &content(size)).await?;
    Ok(upload)
}

async fn age(stage: &Stage, by: Duration) -> Result<u64> {
    let age = "UPDATE blobs SET created_at = created_at - $1::interval WHERE state = 'uploading'";
    stage
        .test_db
        .run(age, &[&format!("{} seconds", by.as_secs())])
        .await
}

#[tokio::test]
async fn an_upload_that_is_given_up_leaves_nothing() -> Result<()> {
    let stage = Stage::new().await?;
    drop(begun(&stage, 700_000).await?);
    eventually(async || Ok(stage.blobs("uploading").await? == 0)).await?;
    let chunks = "SELECT blob_id::text FROM blob_chunks";
    assert_eq!(
        stage.test_db.texts(chunks, &[]).await?.len(),
        1,
        "that of the fixtures"
    );
    // Closing waits for one that has just begun to go.
    let db = with_one_connection(&stage).await?;
    let page = db
        .page_access(&stage.member, stage.pages.root, AccessLevel::Edit)
        .await?;
    let upload = db.begin_upload(&page, name("file")?, 700_000).await?;
    put(upload.blob(), &content(700_000)).await?;
    drop(upload);
    db.close().await;
    assert_eq!(stage.blobs("uploading").await?, 0);
    stage.close().await
}

/// As if the server had been killed: nobody drops anything.
#[tokio::test]
async fn what_a_dead_server_left_goes_after_a_day() -> Result<()> {
    let stage = Stage::new().await?;
    // Files, which stay however old they are.
    let old = "UPDATE blobs SET created_at = '2001-01-01'";
    stage.test_db.run(old, &[]).await?;
    let hour = Duration::from_secs(3600);
    // More than are looked up at once.
    let add = "INSERT INTO blobs (workspace_id, id, store_id, state, size_bytes)
               SELECT $1::uuid, uuidv7(), 1, 'uploading', 5 FROM generate_series(1, 205)";
    stage
        .test_db
        .run(add, &[&stage.world.a.id.0.to_string()])
        .await?;
    let chunks = "INSERT INTO blob_chunks (workspace_id, blob_id, seq, data)
                  SELECT workspace_id, id, 0, 'bytes' FROM blobs WHERE state = 'uploading'";
    assert_eq!(stage.test_db.run(chunks, &[]).await?, 205);
    age(&stage, DEAD_AFTER - hour).await?;
    stage.db.clean_up().await;
    assert_eq!(stage.blobs("uploading").await?, 205);
    age(&stage, hour).await?;
    stage.db.clean_up().await;
    assert_eq!(stage.blobs("uploading").await?, 0);
    assert_eq!(stage.blobs("ready").await?, 1);
    let chunks = "SELECT blob_id::text FROM blob_chunks";
    assert_eq!(stage.test_db.texts(chunks, &[]).await?.len(), 1);
    stage.close().await
}

/// As an import does that was not cleaned up after a crash.
#[tokio::test]
async fn one_that_something_points_at_does_not_keep_the_others() -> Result<()> {
    let stage = Stage::new().await?;
    let uploads = [begun(&stage, 10).await?, begun(&stage, 10).await?];
    let point = "CREATE TABLE pointing AS SELECT workspace_id, id FROM blobs
                  WHERE state = 'uploading' ORDER BY created_at, id LIMIT 1";
    stage.test_db.run(point, &[]).await?;
    let key = "ALTER TABLE pointing ADD FOREIGN KEY (workspace_id, id) REFERENCES blobs";
    stage.test_db.run(key, &[]).await?;
    age(&stage, DEAD_AFTER).await?;
    assert_eq!(stage.db.drop_dead_uploads().await?, 1);
    // Its bytes are gone all the same, and it takes no room.
    let left = "SELECT b.size_bytes || ' ' ||
                       (SELECT count(*) FROM blob_chunks c WHERE c.blob_id = b.id)
                  FROM blobs b WHERE b.state = 'uploading'";
    assert_eq!(
        stage.test_db.texts(left, &[]).await?,
        [Some("0 0".to_owned())]
    );
    drop(uploads);
    stage.close().await
}

#[tokio::test]
async fn an_upload_that_was_cleaned_up_becomes_no_file() -> Result<()> {
    let stage = Stage::new().await?;
    let content = content(10);
    let upload = begun(&stage, 10).await?;
    // The clean-up has come as far as to say that it is gone.
    let given_up =
        "UPDATE blobs SET unused_since = now(), size_bytes = 0 WHERE state = 'uploading'";
    assert_eq!(stage.test_db.run(given_up, &[]).await?, 1);
    let finished = stage.db.finish_upload(upload, stored(&content)).await;
    assert!(
        matches!(finished, Err(DbError::Unavailable(_))),
        "{finished:?}"
    );
    let page = stage
        .db
        .page_access(&stage.member, stage.pages.root, AccessLevel::View);
    assert!(stage.db.page_files(&page.await?).await?.is_empty());
    stage.close().await
}

/// Both at the same time: either it is a file with all its bytes, or it is none.
#[tokio::test]
async fn a_file_that_is_being_made_is_whole_or_gone() -> Result<()> {
    let stage = Stage::new().await?;
    for _ in 0..20 {
        let upload = begun(&stage, 600_000).await?;
        age(&stage, DEAD_AFTER).await?;
        let done = stored(&content(600_000));
        let (finished, dropped) = tokio::join!(
            stage.db.finish_upload(upload, done),
            stage.db.drop_dead_uploads(),
        );
        dropped?;
        let broken = "SELECT f.id::text FROM files f JOIN blobs b ON b.id = f.blob_id
                       WHERE b.size_bytes <> (SELECT coalesce(sum(octet_length(c.data)), 0)
                                                FROM blob_chunks c WHERE c.blob_id = b.id)";
        assert!(
            stage.test_db.texts(broken, &[]).await?.is_empty(),
            "{finished:?}"
        );
        stage
            .test_db
            .run("DELETE FROM files WHERE name = 'file'", &[])
            .await?;
        stage
            .test_db
            .run("DELETE FROM blobs WHERE size_bytes = 600000", &[])
            .await?;
    }
    stage.close().await
}
