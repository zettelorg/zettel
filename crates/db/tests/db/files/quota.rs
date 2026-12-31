//! How much a workspace may have.

use anyhow::Result;
use futures_util::future::join_all;
use zettel_api::{ApiErrorCode, FileId, PartOf};
use zettel_db::{DbError, Refusal};

use super::support::{MIB, Stage, content, name, put, stored, with_connections};
use crate::support::{eventually, refusal, refused_as};

const FULL: Option<ApiErrorCode> = Some(ApiErrorCode::QuotaExceeded);
const MIB_SIZE: u64 = MIB.unsigned_abs();

#[tokio::test]
async fn an_upload_counts_from_its_start_with_all_that_it_announced() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.root;
    stage.leave_room(10 * MIB).await?;
    let first = stage.begin(&stage.member, page, 6 * MIB_SIZE).await?;
    // Neither of the two is too large by itself.
    let second = stage.begin(&stage.admin, page, 4 * MIB_SIZE + 1).await;
    assert_eq!(refusal(second)?, Refusal::NO_ROOM);
    let fits = stage.begin(&stage.admin, page, 4 * MIB_SIZE).await?;
    assert_eq!(refused_as(stage.begin(&stage.owner, page, 1).await), FULL);
    // Nothing of it ever came. The room is free again at once.
    drop(first);
    let again = async || Ok(stage.begin(&stage.admin, page, 6 * MIB_SIZE).await.is_ok());
    eventually(again).await?;
    drop(fits);
    stage.close().await
}

#[tokio::test]
async fn ten_at_once_do_not_get_past_the_limit() -> Result<()> {
    let stage = Stage::new().await?;
    stage.leave_room(3 * MIB + MIB / 2).await?;
    // Each different, so that they are not stored as one.
    let contents: Vec<Vec<u8>> = (0..10_u8).map(|number| vec![number; 1_000_000]).collect();
    let page = stage.pages.root;
    let sending = contents
        .iter()
        .map(|content| stage.send(&stage.member, page, content));
    let (done, refused): (Vec<_>, Vec<_>) =
        join_all(sending).await.into_iter().partition(Result::is_ok);
    assert_eq!((done.len(), refused.len()), (3, 7), "{refused:?}");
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
    let limit = "UPDATE instance_settings SET max_file_bytes = 1048576";
    stage.test_db.run(limit, &[]).await?;
    let page = stage.pages.root;
    stage.begin(&stage.member, page, MIB_SIZE).await?;
    for too_large in [MIB_SIZE + 1, u64::MAX] {
        let refused = stage.begin(&stage.member, page, too_large).await;
        assert_eq!(refusal(refused)?, Refusal::FILE_TOO_LARGE);
    }
    // Whoever cannot write on the page learns nothing about it.
    let stranger = stage.begin(&stage.guest, page, MIB_SIZE + 1).await;
    assert_eq!(refusal(stranger)?, Refusal::NO_PAGE);
    stage.close().await
}

/// If content that somebody else has took less room, anybody could try what the workspace has: fill it up but
/// for a little, send a guess, and see how much is left. The same goes for content that nobody has any more.
#[tokio::test]
async fn room_does_not_tell_whether_the_workspace_has_the_same_bytes() -> Result<()> {
    let stage = Stage::new().await?;
    let (secret, deleted) = (content(1000), content(2000));
    stage
        .send(&stage.admin, stage.pages.shared, &secret)
        .await?;
    stage
        .send(&stage.admin, stage.pages.child, &deleted)
        .await?;
    stage.db.trash_page(&stage.owner, stage.pages.child).await?;
    stage
        .db
        .delete_page(&stage.owner, stage.pages.child)
        .await?;
    let own = content(3000);
    stage.send(&stage.member, stage.pages.diary, &own).await?;
    for guess in [secret, deleted, own, content(4000)] {
        let (before, _) = stage.room_taken().await?;
        stage.send(&stage.member, stage.pages.root, &guess).await?;
        let after = before + MIB / 16;
        assert_eq!(stage.room_taken().await?, (after, after));
    }
    // Two of them were there already, and one more had gone with its page.
    assert_eq!(stage.blobs("ready").await?, 5);
    stage.close().await
}

/// Whoever sees how full a workspace is learns that there is a file on some page, and not which. Many small
/// pictures do not fill one.
#[tokio::test]
async fn room_does_not_tell_how_large_a_file_is() -> Result<()> {
    let stage = Stage::new().await?;
    let step = MIB / 16;
    for (size, takes) in [
        (0, step),
        (1, step),
        (65_536, step),
        (65_537, 2 * step),
        (800_000, 13 * step),
        (MIB_SIZE, MIB),
        (MIB_SIZE + 1, 2 * MIB),
        (9 * MIB_SIZE - 1, 9 * MIB),
    ] {
        let (before, _) = stage.room_taken().await?;
        let upload = stage.begin(&stage.member, stage.pages.diary, size).await?;
        let after = before + takes;
        assert_eq!(stage.room_taken().await?, (after, after), "{size}");
        // What is compared is the same number.
        stage.leave_room(step - 1).await?;
        assert_eq!(
            refused_as(stage.begin(&stage.owner, stage.pages.root, 0).await),
            FULL
        );
        stage.leave_room(100 * MIB).await?;
        drop(upload);
        eventually(async || Ok(stage.room_taken().await? == (before, before))).await?;
    }
    stage.close().await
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
    let full = stage.begin(&stage.member, stage.pages.root, 1).await;
    assert_eq!(refused_as(full), FULL);
    stage.begin(&other, pages.root, 1).await?;
    stage.close().await
}

/// Puts so many files on a page, all with the bytes of the one of the fixtures.
async fn fill(stage: &Stage, page: zettel_api::PageId, count: u32) -> Result<()> {
    let add = "INSERT INTO files (workspace_id, id, page_id, blob_id, name)
               SELECT workspace_id, uuidv7(), $1::uuid, blob_id, 'copy'
                 FROM files, generate_series(1, $2::int) WHERE id = $3::uuid";
    let file = stage.bodies.file.0.to_string();
    let count = count.to_string();
    stage
        .test_db
        .run(add, &[&page.0.to_string(), &count, &file])
        .await?;
    Ok(())
}

#[tokio::test]
async fn a_page_can_have_two_thousand_files() -> Result<()> {
    let stage = Stage::new().await?;
    let (page, from) = (stage.pages.root, stage.pages.extended);
    fill(&stage, page, 1998).await?;
    // Ten at once, and all of them begin.
    let uploads = join_all((0..10).map(|_| stage.begin(&stage.member, page, 1))).await;
    let mut fates = Vec::new();
    for upload in uploads {
        let upload = upload?;
        put(upload.blob(), b"x").await?;
        fates.push(refused_as(
            stage.db.finish_upload(upload, stored(b"x")).await,
        ));
    }
    let full = Some(ApiErrorCode::Conflict);
    assert_eq!(fates[..2], [None, None]);
    assert!(fates[2..].iter().all(|fate| *fate == full), "{fates:?}");
    assert_eq!(
        refusal(stage.begin(&stage.member, page, 1).await)?,
        Refusal::PAGE_IS_FULL
    );

    let level = zettel_api::AccessLevel::View;
    let source = stage.db.page_access(&stage.member, from, level).await?;
    fill(&stage, stage.pages.child, 1999).await?;
    let copy = async |count| {
        let files = vec![stage.bodies.file; count];
        stage
            .db
            .copy_files(&source, &files, stage.pages.child)
            .await
    };
    assert_eq!(refusal(copy(2).await)?, Refusal::PAGE_IS_FULL);
    copy(1).await?;
    assert_eq!(refusal(copy(1).await)?, Refusal::PAGE_IS_FULL);
    stage.close().await
}

#[tokio::test]
async fn the_files_of_a_page_come_in_parts() -> Result<()> {
    let stage = Stage::new().await?;
    fill(&stage, stage.pages.root, 1001).await?;
    let level = zettel_api::AccessLevel::View;
    let page = stage
        .db
        .page_access(&stage.member, stage.pages.root, level)
        .await?;
    let (mut sizes, mut ids, mut after) = (Vec::new(), Vec::<FileId>::new(), None);
    loop {
        let part = stage.db.page_files(&page, PartOf::behind(after)).await?;
        sizes.push(part.items.len());
        ids.extend(part.items.iter().map(|file| file.id));
        after = part.next;
        if after.is_none() {
            break;
        }
        assert_eq!(after, ids.last().copied());
    }
    assert_eq!(sizes, [500, 500, 1]);
    assert!(
        ids.is_sorted_by(|one, next| one < next),
        "each once, and in order"
    );
    stage.close().await
}

/// Whoever writes in a workspace waits while an upload begins or ends, so that has to be as quick with many
/// files as with few.
#[tokio::test]
async fn an_upload_looks_at_no_more_files_when_there_are_more() -> Result<()> {
    let stage = Stage::new().await?;
    // All on one connection, or some of it would be counted later.
    let (db, pool) = with_connections(&stage, 1).await?;
    let level = zettel_api::AccessLevel::Edit;
    let page = db
        .page_access(&stage.member, stage.pages.diary, level)
        .await?;
    let one = async |content: &'static [u8]| -> Result<i64> {
        let read = async || -> Result<i64> {
            let flush = "SELECT pg_stat_force_next_flush()";
            sqlx::query(flush).execute(&pool).await?;
            let read = "SELECT sum(coalesce(seq_tup_read, 0) + coalesce(idx_tup_fetch, 0))::bigint
                          FROM pg_stat_user_tables
                         WHERE relname IN ('files', 'blobs', 'workspace_storage')";
            Ok(sqlx::query_scalar(read).fetch_one(&pool).await?)
        };
        let before = read().await?;
        let upload = db
            .begin_upload(&page, name("x")?, content.len() as u64)
            .await?;
        put(upload.blob(), content).await?;
        db.finish_upload(upload, stored(content)).await?;
        Ok(read().await? - before)
    };
    one(b"warm").await?;
    let few = one(b"few").await?;
    assert!(few > 0, "nothing is counted");
    let workspace = stage.world.a.id.0;
    for many in [
        "INSERT INTO blobs (workspace_id, id, store_id, state, size_bytes, charged_bytes, sha256, media_type)
         SELECT $1, uuidv7(), 1, 'ready', 1, storage_charge(1), sha256(n::text::bytea), 'x'
           FROM generate_series(1, 5000) n",
        "INSERT INTO files (workspace_id, id, page_id, blob_id, name)
         SELECT $1, uuidv7(), f.page_id, b.id, 'x' FROM files f JOIN blobs b ON b.workspace_id = $1
          WHERE f.name = 'report.pdf' AND f.workspace_id = $1",
    ] {
        sqlx::query(many).bind(workspace).execute(&pool).await?;
    }
    sqlx::query("ANALYZE").execute(&pool).await?;
    let many = one(b"many").await?;
    assert!(many <= few + 20, "{few} rows, and now {many}");
    db.close().await;
    stage.close().await
}

/// The sum is kept by triggers, so whoever changes what files take changes it as well.
#[tokio::test]
async fn the_sum_is_right_whatever_happens() -> Result<()> {
    let stage = Stage::new().await?;
    let id = stage.world.a.id.0.to_string();
    for change in [
        "UPDATE blobs SET charged_bytes = charged_bytes + 5000000 WHERE workspace_id = $1::uuid",
        "UPDATE blobs SET unused_since = now() WHERE workspace_id = $1::uuid",
        "INSERT INTO blobs (workspace_id, id, store_id, state, size_bytes, charged_bytes)
         SELECT $1::uuid, uuidv7(), 1, 'uploading', n, storage_charge(n) FROM generate_series(1, 9) n",
        "DELETE FROM blobs WHERE workspace_id = $1::uuid AND size_bytes IN (3, 4)",
    ] {
        assert!(stage.test_db.run(change, &[&id]).await? > 0);
        let (kept, counted) = stage.room_taken().await?;
        assert_eq!(kept, counted, "{change}");
    }
    let too_little = "UPDATE blobs SET charged_bytes = 1 WHERE workspace_id = $1::uuid";
    assert!(stage.test_db.run(too_little, &[&id]).await.is_err());
    let failed = stage.begin(&stage.guest, stage.pages.root, 1).await;
    assert!(matches!(failed, Err(DbError::Refused(_))));
    stage.close().await
}
