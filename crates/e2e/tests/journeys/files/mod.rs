//! Files on their way: slow, broken, too many at once, and a server or a database that goes away meanwhile.

mod access;
mod breaks;
mod crowds;
pub(crate) mod slow;

use anyhow::Result;
use zettel_api::{FileId, FileList, PageId, StoredFile};
use zettel_e2e::{CallError, Member, Stage, until};

/// In this size files are stored.
pub(crate) const CHUNK: usize = 256 * 1024;

/// Bytes that are different everywhere.
pub(crate) fn content(size: usize) -> Vec<u8> {
    let numbers = (0_u32..).flat_map(u32::to_le_bytes);
    numbers.take(size).collect()
}

pub(crate) async fn upload(
    who: &Member,
    page: PageId,
    bytes: Vec<u8>,
) -> Result<StoredFile, CallError> {
    let upload = who.call("upload_file", &[&page]).query("name", "whole.bin");
    upload.file(bytes).get().await
}

async fn download(who: &Member, page: PageId, file: FileId) -> Result<Vec<u8>, CallError> {
    who.call("download_file", &[&page, &file]).bytes().await
}

async fn listed(who: &Member, page: PageId) -> Result<Vec<StoredFile>, CallError> {
    let list: FileList = who.call("list_files", &[&page]).get().await?;
    Ok(list.items)
}

async fn count(stage: &Stage, sql: &'static str) -> Result<usize> {
    let rows = stage.db.texts(sql, &[]).await?;
    Ok(rows
        .into_iter()
        .flatten()
        .next()
        .unwrap_or_default()
        .parse()?)
}

/// How many uploads have their room.
async fn under_way(stage: &Stage) -> Result<usize> {
    count(
        stage,
        "SELECT count(*)::text FROM blobs WHERE state = 'uploading'",
    )
    .await
}

async fn chunks(stage: &Stage) -> Result<usize> {
    count(stage, "SELECT count(*)::text FROM blob_chunks").await
}

/// Waits until so many uploads are under way, and so many chunks are stored.
async fn until_there_are(stage: &Stage, uploads: usize, stored: usize) -> Result<()> {
    until("the uploads and chunks are as expected", async || {
        Ok((under_way(stage).await?, chunks(stage).await?) == (uploads, stored))
    })
    .await
}

#[tokio::test]
async fn a_file_comes_back_as_it_was_sent() -> Result<()> {
    let stage = Stage::new().await?;
    let (member, page) = (stage.member(&stage.world.a.member)?, stage.pages.root);
    let sent = content(5 * CHUNK + 77);
    let file = upload(&member, page, sent.clone()).await?;
    assert_eq!(listed(&member, page).await?, std::slice::from_ref(&file));
    assert!(download(&member, page, file.id).await? == sent);
    stage.end().await
}
