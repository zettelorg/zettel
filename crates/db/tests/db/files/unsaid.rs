//! Files of which nobody says how large they are, as when the server fetches one: room is taken as they come.

use anyhow::Result;
use zettel_api::ApiErrorCode;
use zettel_db::Refusal;
use zettel_db::files::{Announced, CHUNK_BYTES};

use super::support::{MIB, Stage, content, put, stored};
use crate::support::{eventually, refusal, refused_as};

const STEP: i64 = MIB / 16;

/// Afterwards it takes as much as one whose size was said.
#[tokio::test]
async fn it_counts_what_it_is_in_the_end() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.root;
    for (size, takes) in [
        (0, STEP),
        (5, STEP),
        (CHUNK_BYTES, 4 * STEP),
        (3 * CHUNK_BYTES + 1, 13 * STEP),
        (9 * CHUNK_BYTES, 3 * MIB),
    ] {
        let (before, _) = stage.room_taken().await?;
        // The length is in there, or some would be the same bytes.
        let content = content(size);
        let upload = stage
            .begin_any(&stage.member, page, Announced::Unknown)
            .await?;
        let mut so_far = 0;
        for piece in content.chunks(CHUNK_BYTES) {
            so_far += piece.len() as u64;
            upload.make_room(so_far).await?;
            let (taken, counted) = stage.room_taken().await?;
            assert_eq!(taken, counted);
            assert!(taken - before >= i64::try_from(so_far)?, "{size}: {taken}");
        }
        put(upload.blob(), &content).await?;
        let file = stage.db.finish_upload(upload, stored(&content)).await?;
        assert_eq!(file.size_bytes as usize, size);
        let after = before + takes;
        assert_eq!(stage.room_taken().await?, (after, after), "{size}");
    }
    stage.close().await
}

/// It asks for twice as much each time, and gets what is left if that is enough.
#[tokio::test]
async fn all_the_room_there_is_can_be_used_and_no_more() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.root;
    let limit = "UPDATE instance_settings SET max_file_bytes = 5 * 1048576";
    stage.test_db.run(limit, &[]).await?;
    let mib = MIB.unsigned_abs();
    stage.leave_room(3 * MIB).await?;
    let upload = stage
        .begin_any(&stage.member, page, Announced::Unknown)
        .await?;
    upload.make_room(2 * mib).await?;
    upload.make_room(3 * mib).await?;
    let full = upload.make_room(3 * mib + 1).await;
    assert_eq!(refusal(full)?, Refusal::NO_ROOM);
    stage.leave_room(100 * MIB).await?;
    upload.make_room(5 * mib).await?;
    let too_large = upload.make_room(5 * mib + 1).await;
    assert_eq!(refusal(too_large)?, Refusal::FILE_TOO_LARGE);
    let (before, _) = stage.room_taken().await?;
    drop(upload);
    let after = before - 5 * MIB;
    eventually(async || Ok(stage.room_taken().await? == (after, after))).await?;

    // The smallest file fits where only the smallest fits.
    stage.leave_room(STEP).await?;
    let small = stage
        .begin_any(&stage.member, page, Announced::Unknown)
        .await?;
    put(small.blob(), b"x").await?;
    stage.db.finish_upload(small, stored(b"x")).await?;
    let none = stage
        .begin_any(&stage.member, page, Announced::Unknown)
        .await;
    assert_eq!(refused_as(none), Some(ApiErrorCode::QuotaExceeded));
    stage.close().await
}
