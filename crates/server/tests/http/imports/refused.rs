//! Archives that are no export, or a dangerous one.

use std::io::{Cursor, Write as _};

use anyhow::Result;
use axum::http::Method;
use serde_json::json;
use zettel_api::{ApiErrorCode, ImportProblem, ImportStatus};
use zettel_test_support::trilium::{TriliumNote, export};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use super::support::Stage;

fn zip(files: &[(&str, &[u8])]) -> Result<Vec<u8>> {
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, content) in files {
        writer.start_file(*name, options)?;
        writer.write_all(content)?;
    }
    Ok(writer.finish()?.into_inner())
}

#[tokio::test]
async fn an_archive_that_is_no_export_says_why_and_leaves_nothing() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let meta = |files: serde_json::Value| {
        json!({ "formatVersion": 2, "files": files })
            .to_string()
            .into_bytes()
    };
    let markdown = TriliumNote::text("a00000000000", "A", "# A").as_markdown();
    let truncated = {
        let mut whole = export(&[TriliumNote::text("a00000000000", "A", "<p>A</p>")])?;
        whole.truncate(whole.len() - 30);
        whole
    };
    let nothing: &[u8] = b"";
    for (what, bytes, problem) in [
        ("a text", b"Dear diary".to_vec(), ImportProblem::NotAZip),
        ("nothing", nothing.to_vec(), ImportProblem::NotAZip),
        ("a part of an export", truncated, ImportProblem::NotAZip),
        (
            "photos",
            zip(&[("a.jpg", b"jpg")])?,
            ImportProblem::NotAnExport,
        ),
        (
            "something else for Zettel",
            zip(&[("zettel/export.json", b"{\"name\": \"npm\"}")])?,
            ImportProblem::NotAZettelExport,
        ),
        (
            "an export of a later version",
            zip(&[(
                "zettel/export.json",
                b"{\"format\": \"zettel-export\", \"version\": 2}",
            )])?,
            ImportProblem::NewerExport,
        ),
        (
            "other metadata",
            zip(&[("!!!meta.json", b"{\"name\": \"npm\"}")])?,
            ImportProblem::NotATriliumExport,
        ),
        ("Markdown", export(&[markdown])?, ImportProblem::WrongFormat),
        (
            "a way out",
            zip(&[
                ("!!!meta.json", &meta(json!([]))),
                ("../../etc/passwd", b"x"),
            ])?,
            ImportProblem::Unsafe,
        ),
        (
            "a bomb",
            zip(&[
                ("!!!meta.json", &meta(json!([]))),
                ("bomb", &vec![0; 40 << 20]),
            ])?,
            ImportProblem::Unsafe,
        ),
        (
            "a way out beside the pages of Zettel",
            zip(&[("zettel/export.json", b"{}"), ("/etc/passwd", b"x")])?,
            ImportProblem::Unsafe,
        ),
        (
            "a bomb among the files of a page of Zettel",
            zip(&[
                ("Trip/_files/x.png", &vec![b' '; 40 << 20]),
                ("zettel/export.json", b"{}"),
            ])?,
            ImportProblem::Unsafe,
        ),
        (
            "too many notes",
            zip(&[("!!!meta.json", &meta(json!(vec![json!({}); 120_001])))])?,
            ImportProblem::TooLarge,
        ),
    ] {
        assert_eq!(stage.problem(member, bytes).await?, problem, "{what}");
    }
    let left = "SELECT (SELECT count(*) FROM blobs) + (SELECT count(*) FROM import_items) || ''";
    assert_eq!(stage.count(left).await?, 0);
    stage.end().await
}

#[tokio::test]
async fn an_export_without_notes_is_an_import_without_pages() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let (import, report) = stage.ready(member, export(&[])?).await?;
    assert_eq!((report.notes_in_export, report.importable), (0, 0));
    let root = stage
        .started(member, import, stage.pages.team.top())
        .await?;
    let done = stage.settled(member, import).await?;
    let ImportStatus::Done { root_page_id, .. } = done else {
        anyhow::bail!("{done:?}");
    };
    assert_eq!(root_page_id, root);
    stage.end().await
}

#[tokio::test]
async fn an_upload_has_to_fit_before_it_begins() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let limit = "UPDATE instance_settings SET max_import_bytes = 1048576";
    stage.test_db.run(limit, &[]).await?;
    let large = stage.send(member, vec![0; (1 << 20) + 1]).await?;
    assert_eq!(large.refused_as()?, (413, ApiErrorCode::PayloadTooLarge));
    let uri = format!("/api/workspaces/{}/imports?name=a.zip", stage.world.a.id.0);
    let silent = stage
        .app
        .call(Method::POST, &uri)
        .cookie(member)
        .send()
        .await?;
    assert_eq!(silent.refused_as()?, (400, ApiErrorCode::BadRequest));
    stage.upload(member, b"PK".to_vec()).await?;
    let second = stage.send(member, b"PK".to_vec()).await?;
    let is_over = second.status == 201;
    assert!(is_over || second.refused_as()? == (409, ApiErrorCode::ImportRunning));
    stage.end().await
}
