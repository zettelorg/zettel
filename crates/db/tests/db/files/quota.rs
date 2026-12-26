//! How much a workspace may have.

use anyhow::Result;
use futures_util::future::join_all;
use zettel_api::ApiErrorCode;
use zettel_db::{DbError, Refusal};

use super::support::{Stage, content, put, stored};
use crate::support::{eventually, refusal, refused_as};

const FULL: Option<ApiErrorCode> = Some(ApiErrorCode::QuotaExceeded);

#[tokio::test]
async fn an_upload_counts_from_its_start_with_all_that_it_announced() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.root;
    stage.leave_room(1000).await?;
    let first = stage.begin(&stage.member, page, 600).await?;
    // Neither of the two is too large by itself.
    let second = stage.begin(&stage.admin, page, 401).await;
    assert_eq!(refusal(second)?, Refusal::NO_ROOM);
    let fits = stage.begin(&stage.admin, page, 400).await?;
    assert_eq!(refused_as(stage.begin(&stage.owner, page, 1).await), FULL);
    // Nothing of it ever came. The room is free again at once.
    drop(first);
    eventually(async || Ok(stage.begin(&stage.admin, page, 600).await.is_ok())).await?;
    drop(fits);
    stage.close().await
}

#[tokio::test]
async fn ten_at_once_do_not_get_past_the_limit() -> Result<()> {
    let stage = Stage::new().await?;
    stage.leave_room(3_500).await?;
    // Each different, so that they are not stored as one.
    let contents: Vec<Vec<u8>> = (0..10_u8).map(|number| vec![number; 1000]).collect();
    let page = stage.pages.root;
    let sending = contents
        .iter()
        .map(|content| stage.send(&stage.member, page, content));
    let (done, refused): (Vec<_>, Vec<_>) =
        join_all(sending).await.into_iter().partition(Result::is_ok);
    assert_eq!((done.len(), refused.len()), (3, 7));
    assert!(
        refused
            .into_iter()
            .all(|refused| refused_as(refused) == FULL)
    );
    stage.close().await
}

#[tokio::test]
async fn a_file_has_a_limit_of_its_own() -> Result<()> {
    let stage = Stage::new().await?;
    let mebibyte = 1024 * 1024;
    let limit = "UPDATE instance_settings SET max_file_bytes = 1048576";
    stage.test_db.run(limit, &[]).await?;
    let page = stage.pages.root;
    stage.begin(&stage.member, page, mebibyte).await?;
    for too_large in [mebibyte + 1, u64::MAX] {
        let refused = stage.begin(&stage.member, page, too_large).await;
        assert_eq!(refusal(refused)?, Refusal::FILE_TOO_LARGE);
    }
    // Whoever cannot write on the page learns nothing about it.
    let stranger = stage.begin(&stage.guest, page, mebibyte + 1).await;
    assert_eq!(refusal(stranger)?, Refusal::NO_PAGE);
    stage.close().await
}

/// If content that somebody else has took no room, anybody could try what the workspace has: fill it up
/// but for a little, send a guess, and see whether there is less room than before.
#[tokio::test]
async fn room_does_not_tell_whether_somebody_has_the_same_bytes() -> Result<()> {
    let stage = Stage::new().await?;
    let secret = content(1000);
    stage
        .send(&stage.admin, stage.pages.shared, &secret)
        .await?;
    stage.leave_room(5000).await?;
    for guess in [secret.clone(), vec![7; 1000]] {
        let before = room_left(&stage).await?;
        stage.send(&stage.member, stage.pages.root, &guess).await?;
        // At once, and not when the second copy is gone.
        assert_eq!(room_left(&stage).await?, before - 1000);
        // Their own again is nothing new to them.
        stage.send(&stage.member, stage.pages.diary, &guess).await?;
        assert_eq!(room_left(&stage).await?, before - 1000);
    }
    stage.close().await
}

/// The bytes that came for nothing go after the answer. Until then they must not count either, or whoever
/// sends the next file fast enough would find out.
#[tokio::test]
async fn a_second_copy_takes_no_room_from_the_moment_the_file_is_there() -> Result<()> {
    let stage = Stage::new().await?;
    let note = [
        "CREATE TABLE seen (id BIGSERIAL, was TEXT)",
        "CREATE FUNCTION note() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
           INSERT INTO seen (was) VALUES (NEW.state || ' ' || NEW.size_bytes); RETURN NULL; END $$",
        "CREATE TRIGGER note AFTER UPDATE ON blobs FOR EACH ROW EXECUTE FUNCTION note()",
    ];
    for sql in note {
        stage.test_db.run(sql, &[]).await?;
    }
    for expected in ["ready 5", "uploading 0"] {
        stage.test_db.run("DELETE FROM seen", &[]).await?;
        stage
            .send(&stage.member, stage.pages.root, b"12345")
            .await?;
        let first = "SELECT was FROM seen ORDER BY id LIMIT 1";
        assert_eq!(
            stage.test_db.texts(first, &[]).await?,
            [Some(expected.to_owned())]
        );
    }
    stage.close().await
}

/// The largest upload that somebody could begin now, found by trying.
async fn room_left(stage: &Stage) -> Result<u64> {
    let (mut fits, mut too_much) = (0, 10_000);
    while too_much - fits > 1 {
        let size = u64::midpoint(fits, too_much);
        match stage.begin(&stage.member, stage.pages.root, size).await {
            Ok(upload) => {
                fits = size;
                drop(upload);
                let gone = async || Ok(stage.blobs("uploading").await? == 0);
                eventually(gone).await?;
            }
            Err(DbError::Refused(Refusal::NO_ROOM)) => too_much = size,
            Err(other) => return Err(other.into()),
        }
    }
    Ok(fits)
}

#[tokio::test]
async fn a_limit_that_was_lowered_meanwhile_counts_at_the_end() -> Result<()> {
    let stage = Stage::new().await?;
    let upload = stage.begin(&stage.member, stage.pages.root, 5).await?;
    put(upload.blob(), b"12345").await?;
    stage.leave_room(-1).await?;
    let finished = stage.db.finish_upload(upload, stored(b"12345")).await;
    assert_eq!(refused_as(finished), FULL);
    stage.close().await
}

#[tokio::test]
async fn another_workspace_has_room_of_its_own() -> Result<()> {
    let stage = Stage::new().await?;
    stage.leave_room(0).await?;
    let b = &stage.world.b;
    let pages = zettel_test_support::fixtures::PageWorld::create(&stage.test_db, b).await?;
    let other = crate::support::scope(&stage.db, &b.member, b.id).await?;
    assert_eq!(
        refused_as(stage.begin(&stage.member, stage.pages.root, 1).await),
        FULL
    );
    stage.begin(&other, pages.root, 1).await?;
    stage.close().await
}
