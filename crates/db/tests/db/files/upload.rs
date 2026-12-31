//! From the first byte of an upload to a file on a page.

use anyhow::Result;
use zettel_api::{AccessLevel, ApiErrorCode, FileKind, PageId, PartOf};
use zettel_db::files::{CHUNK_BYTES, Upload};
use zettel_db::{DbError, Refusal, Scope};
use zettel_test_support::fixtures::PageWorld;

use super::support::{Stage, content, name, put, read, stored};
use crate::support::{eventually, refusal, refused_as, scope};

/// The files that `reader` sees on a page, by name.
async fn files(stage: &Stage, reader: &Scope, page: PageId) -> Result<Vec<String>> {
    let page = stage
        .db
        .page_access(reader, page, AccessLevel::View)
        .await?;
    let files = stage.db.page_files(&page, PartOf::default()).await?;
    Ok(files
        .items
        .into_iter()
        .map(|file| file.name.into())
        .collect())
}

#[tokio::test]
async fn a_file_is_on_its_page_and_has_what_was_sent() -> Result<()> {
    let stage = Stage::new().await?;
    let sent = [b"\x89PNG\r\n\x1a\n".as_slice(), &content(2 * CHUNK_BYTES)].concat();
    let file = stage
        .send(&stage.member, stage.pages.extended, &sent)
        .await?;
    assert_eq!(
        (file.kind, file.size_bytes as usize),
        (FileKind::Image, sent.len())
    );
    // Oldest first.
    let listed = files(&stage, &stage.guest, stage.pages.extended).await?;
    assert_eq!(listed, ["report.pdf", "file"]);
    let page = stage
        .db
        .page_access(&stage.guest, stage.pages.extended, AccessLevel::View);
    let served = stage.db.file_on_page(&page.await?, file.id).await?;
    assert_eq!(
        (served.media.mime(), served.size),
        ("image/png", sent.len() as u64)
    );
    assert!(read(&served.blob, 0..sent.len()).await? == sent);
    let empty = stage.send(&stage.member, stage.pages.extended, b"").await?;
    assert_eq!((empty.kind, empty.size_bytes), (FileKind::Document, 0));
    stage.close().await
}

/// Whoever knows the id of a file and can read some page still has to know the right page.
#[tokio::test]
async fn a_file_is_found_by_the_address_of_its_page_only() -> Result<()> {
    let stage = Stage::new().await?;
    let pages = &stage.pages;
    let file = stage.send(&stage.member, pages.diary, b"private").await?;
    for (reader, page) in [(&stage.member, pages.root), (&stage.owner, pages.root)] {
        let page = stage
            .db
            .page_access(reader, page, AccessLevel::View)
            .await?;
        let found = stage.db.file_on_page(&page, file.id).await;
        assert_eq!(refusal(found)?, Refusal::NO_FILE);
        let none = stage
            .db
            .file_on_page(&page, zettel_api::FileId::generate())
            .await;
        assert_eq!(refusal(none)?, Refusal::NO_FILE);
    }
    stage.close().await
}

#[tokio::test]
async fn nothing_is_served_before_all_of_it_is_there() -> Result<()> {
    let stage = Stage::new().await?;
    let content = content(2 * CHUNK_BYTES);
    let upload = stage
        .begin(&stage.member, stage.pages.root, content.len() as u64)
        .await?;
    put(upload.blob(), &content[..CHUNK_BYTES]).await?;
    assert!(
        files(&stage, &stage.member, stage.pages.root)
            .await?
            .is_empty()
    );
    // Whoever says that it is all there is not believed.
    let finished = stage.db.finish_upload(upload, stored(&content)).await;
    assert!(
        matches!(finished, Err(DbError::Internal(_))),
        "{finished:?}"
    );
    assert!(
        files(&stage, &stage.member, stage.pages.root)
            .await?
            .is_empty()
    );
    eventually(async || Ok(stage.blobs("uploading").await? == 0)).await?;
    // Even a row that names such bytes shows nothing of them.
    let half = stage
        .begin(&stage.member, stage.pages.root, content.len() as u64)
        .await?;
    let id = "00000000-0000-7000-8000-000000000001";
    let forge = "INSERT INTO files (workspace_id, id, page_id, blob_id, name)
                 SELECT workspace_id, $1::uuid, $2::uuid, id, 'half' FROM blobs
                  WHERE state = 'uploading'";
    let page = stage.pages.root.0.to_string();
    assert_eq!(stage.test_db.run(forge, &[id, &page]).await?, 1);
    assert!(
        files(&stage, &stage.member, stage.pages.root)
            .await?
            .is_empty()
    );
    let page = stage
        .db
        .page_access(&stage.member, stage.pages.root, AccessLevel::View)
        .await?;
    let found = stage
        .db
        .file_on_page(&page, zettel_api::FileId(id.parse()?))
        .await;
    assert_eq!(refusal(found)?, Refusal::NO_FILE);
    drop(half);
    stage.close().await
}

/// An upload of one byte that has come, and is not a file yet.
async fn nearly_done(stage: &Stage, who: &Scope, page: PageId) -> Result<Upload> {
    let upload = stage.begin(who, page, 1).await?;
    put(upload.blob(), b"x").await?;
    Ok(upload)
}

#[tokio::test]
async fn access_is_looked_at_again_at_the_end() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages) = (&stage.db, &stage.pages);
    let trashed = nearly_done(&stage, &stage.member, pages.child).await?;
    let taken_away = nearly_done(&stage, &stage.member, pages.shared).await?;
    let left = nearly_done(&stage, &stage.member, pages.root).await?;
    db.trash_page(&stage.member, pages.child).await?;
    let revoke = "DELETE FROM access_grants WHERE access_list_id = $1::uuid AND user_id = $2::uuid";
    let (list, member) = (
        pages.shared_list.0.to_string(),
        stage.member.user_id().0.to_string(),
    );
    assert_eq!(stage.test_db.run(revoke, &[&list, &member]).await?, 1);
    for (upload, code) in [
        (trashed, ApiErrorCode::PageTrashed),
        (taken_away, ApiErrorCode::NotFound),
    ] {
        let finished = db.finish_upload(upload, stored(b"x")).await;
        assert_eq!(refused_as(finished), Some(code));
    }
    db.remove_member(&stage.owner, stage.member.user_id())
        .await?;
    let finished = db.finish_upload(left, stored(b"x")).await;
    assert!(refused_as(finished).is_some());
    let files = "SELECT id::text FROM files WHERE name = 'file'";
    assert!(stage.test_db.texts(files, &[]).await?.is_empty());
    stage.close().await
}

#[tokio::test]
async fn only_those_who_may_edit_the_page_begin_an_upload() -> Result<()> {
    let stage = Stage::new().await?;
    let pages = &stage.pages;
    for (who, page, code) in [
        (&stage.guest, pages.extended, ApiErrorCode::Forbidden),
        (&stage.guest, pages.root, ApiErrorCode::NotFound),
        (&stage.owner, pages.restricted, ApiErrorCode::NotFound),
        (&stage.member, pages.trashed, ApiErrorCode::PageTrashed),
    ] {
        assert_eq!(refused_as(stage.begin(who, page, 1).await), Some(code));
    }
    // By somebody who could do so when they began to wait for their turn.
    let page = stage
        .db
        .page_access(&stage.member, pages.root, AccessLevel::Edit)
        .await?;
    stage.db.trash_page(&stage.member, pages.root).await?;
    let late = stage.db.begin_upload(&page, name("late")?, 1_u64).await;
    assert_eq!(refused_as(late), Some(ApiErrorCode::PageTrashed));
    assert_eq!(stage.blobs("uploading").await?, 0);
    stage.close().await
}

#[tokio::test]
async fn equal_bytes_are_stored_once_in_a_workspace_and_never_shared_with_another() -> Result<()> {
    let stage = Stage::new().await?;
    let sent = content(CHUNK_BYTES + 1);
    // Ten at once, by two people, on pages with different readers.
    let (admin, member) = (&stage.admin, &stage.member);
    let sending = (0..10).map(|number| {
        if number % 2 == 0 {
            stage.send(admin, stage.pages.shared, &sent)
        } else {
            stage.send(member, stage.pages.diary, &sent)
        }
    });
    let ids: Vec<_> = futures_util::future::try_join_all(sending).await?;
    let mut ids: Vec<_> = ids.into_iter().map(|file| file.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 10, "each is a file of its own");
    // With the one of the fixtures.
    assert_eq!(stage.blobs("ready").await?, 2);
    assert_eq!(stage.blobs("uploading").await?, 0);
    stage.db.clean_up_dropped().await;
    // Two chunks, and that of the fixtures.
    let chunks = "SELECT count(*)::text FROM blob_chunks";
    assert_eq!(
        stage.test_db.texts(chunks, &[]).await?,
        [Some("3".to_owned())]
    );

    let b = &stage.world.b;
    let pages = PageWorld::create(&stage.test_db, b).await?;
    let other = scope(&stage.db, &b.member, b.id).await?;
    stage.send(&other, pages.root, &sent).await?;
    assert_eq!(stage.blobs("ready").await?, 3);
    stage.close().await
}

/// The ZIP of an import is deleted with it, so a file must not rest on it.
#[tokio::test]
async fn an_archive_is_not_shared_with_a_page() -> Result<()> {
    let stage = Stage::new().await?;
    let zip = b"PK\x03\x04 and so on";
    stage.send(&stage.member, stage.pages.root, zip).await?;
    let archive = "UPDATE blobs SET state = 'archive' WHERE media_type = 'application/zip'";
    assert_eq!(stage.test_db.run(archive, &[]).await?, 1);
    stage.send(&stage.member, stage.pages.root, zip).await?;
    let same = "SELECT state FROM blobs WHERE media_type = 'application/zip' ORDER BY state";
    let states = stage.test_db.texts(same, &[]).await?;
    assert_eq!(
        states,
        ["archive", "ready"].map(|state| Some(state.to_owned()))
    );
    stage.close().await
}
