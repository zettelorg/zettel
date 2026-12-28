//! How an export is sent.

use anyhow::{Context as _, Result};
use axum::http::header;
use futures_util::StreamExt as _;
use zettel_api::PageId;

use super::support::{By, Stage, Unpacked};

#[tokio::test]
async fn the_answer_is_a_download_that_is_sent_as_it_is() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let call = stage.call(By::Person(&a.member), "/export");
    let answer = call
        .header(header::ACCEPT_ENCODING, "br, gzip")
        .send()
        .await?;
    let said = |name: header::HeaderName| answer.headers.get(name).and_then(|it| it.to_str().ok());
    assert_eq!(said(header::CONTENT_TYPE), Some("application/zip"));
    assert_eq!(
        said(header::CONTENT_DISPOSITION),
        Some("attachment; filename=\"Workspace a.zip\"; filename*=UTF-8''Workspace%20a.zip")
    );
    assert_eq!(said(header::CACHE_CONTROL), Some("private, no-store"));
    assert_eq!(said(header::X_CONTENT_TYPE_OPTIONS), Some("nosniff"));
    // A ZIP is packed already, and nobody knows how long it gets.
    assert_eq!(said(header::CONTENT_ENCODING), None);
    assert_eq!(said(header::CONTENT_LENGTH), None);
    assert_eq!(&answer.body[..4], b"PK\x03\x04");

    let page = format!("/pages/{}/export?format=html", stage.pages.extended.0);
    let of_page = stage.get(By::Person(&a.guest), &page).await?;
    let name = of_page
        .headers
        .get(header::CONTENT_DISPOSITION)
        .context("no name")?;
    assert!(
        name.to_str()?.contains("filename=\"Notes for Gus.zip\""),
        "{name:?}"
    );
    stage.db.close().await
}

/// Through everything that is around a route: the first bytes are there before the last page is read, so no
/// layer gathers the answer, and a workspace of any size takes the memory of one page.
#[tokio::test]
async fn the_first_bytes_arrive_before_the_last_page_is_read() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let call = stage.call(By::Person(&a.member), "/export");
    let answer = call
        .header(header::ACCEPT_ENCODING, "br, gzip")
        .unread()
        .await?;
    assert!(answer.status().is_success());
    let mut body = answer.into_body().into_data_stream();
    let first = body.next().await.context("no bytes")??;
    assert!(!first.is_empty());
    let renamed = stage
        .db
        .run("UPDATE pages SET title = 'Named afterwards'", &[])
        .await?;
    assert!(renamed > 5);
    let mut all = first.to_vec();
    while let Some(piece) = body.next().await {
        all.extend_from_slice(&piece?);
    }
    let export = Unpacked::read(&all)?;
    let records = export.records()?;
    // In the order in which they were written.
    let written = export.names.iter().filter_map(|name| {
        let id = name.strip_prefix("zettel/pages/")?.strip_suffix(".json")?;
        records.get(&PageId(id.parse().ok()?))
    });
    let titles: Vec<&str> = written.map(|record| record.title.as_str()).collect();
    assert_eq!(titles.first(), Some(&"Plan"), "{titles:?}");
    assert_eq!(titles.last(), Some(&"Named afterwards"), "{titles:?}");
    // Where each one is was planned before the first byte, and stays.
    assert!(export.entries.contains_key("Shared with me/Minutes.md"));
    export.manifest()?;
    stage.db.close().await
}
