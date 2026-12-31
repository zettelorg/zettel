//! Uploading and copying, as a client sees it. What each may do is tested with the database, in
//! `crates/db/tests/db/files`, and slow clients in `tests/files.rs`.

use anyhow::{Context as _, Result};
use axum::http::{Method, StatusCode, header};
use serde_json::json;
use zettel_api::{ApiErrorCode, CopiedFileList, TokenScope};
use zettel_test_support::fixtures::Actor;

use super::support::{PNG, Stage};
use crate::support::Answer;

async fn send(stage: &Stage, who: &Actor, query: &str, bytes: &[u8]) -> Result<Answer> {
    let call = stage.call(who, Method::POST, stage.pages.extended, query);
    call.bytes(bytes).send().await
}

#[tokio::test]
async fn an_upload_needs_a_name_a_size_and_the_right_to_write() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    for (who, query, expected) in [
        (&a.member, "", (400, ApiErrorCode::BadRequest)),
        (&a.member, "?name=", (400, ApiErrorCode::BadRequest)),
        (&a.member, "?name=..", (400, ApiErrorCode::BadRequest)),
        // May comment.
        (&a.guest, "?name=a.png", (403, ApiErrorCode::Forbidden)),
        (
            &stage.world.outsider,
            "?name=a.png",
            (404, ApiErrorCode::NotFound),
        ),
    ] {
        let refused = send(&stage, who, query, PNG).await?;
        assert_eq!(refused.refused_as()?, expected, "{query}");
    }
    let upload = || stage.call(&a.member, Method::POST, stage.pages.extended, "?name=a.png");
    let unknown = upload().send().await?;
    assert_eq!(unknown.refused_as()?, (400, ApiErrorCode::BadRequest));
    // Says less, or more, than it sends. Over HTTP/1.1 neither gets this far.
    for size in ["1", "100"] {
        let wrong = upload()
            .header(header::CONTENT_LENGTH, size)
            .json("not one byte")
            .send()
            .await?;
        assert_eq!(
            wrong.refused_as()?,
            (400, ApiErrorCode::BadRequest),
            "{size}"
        );
    }
    let left = "SELECT name FROM files WHERE name <> 'report.pdf'";
    assert!(stage.db.texts(left, &[]).await?.is_empty());
    stage.db.close().await
}

#[tokio::test]
async fn what_is_too_large_is_refused_before_it_comes() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let announce = async |size: u64| {
        let call = stage.call(member, Method::POST, stage.pages.extended, "?name=a.bin");
        call.header(header::CONTENT_LENGTH, size.to_string())
            .send()
            .await
    };
    // 256 MiB is what a new server takes.
    let too_large = announce(256 * 1024 * 1024 + 1).await?;
    assert_eq!(
        too_large.refused_as()?,
        (413, ApiErrorCode::PayloadTooLarge)
    );
    // Room for one of a MiB, and for none above that, which counts two.
    let full = "UPDATE instance_settings SET workspace_quota_bytes = 2097152";
    stage.db.run(full, &[]).await?;
    assert_eq!(
        announce(1024 * 1024 + 1).await?.refused_as()?,
        (413, ApiErrorCode::QuotaExceeded)
    );
    assert_eq!(
        send(&stage, member, "?name=a.txt", b"x").await?.status,
        StatusCode::CREATED
    );
    stage.db.close().await
}

/// Neither the answer nor what is left behind says that somebody had it before.
#[tokio::test]
async fn sending_what_the_workspace_has_already_looks_like_anything_else() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let secret = stage.upload(stage.pages.diary, "a.png", PNG).await?;
    let guess = stage.call(&a.owner, Method::POST, stage.pages.root, "?name=a.png");
    let guess = guess.bytes(PNG).send().await?;
    let miss = stage.call(&a.owner, Method::POST, stage.pages.root, "?name=a.png");
    let miss = miss.bytes([PNG, b"!"].concat()).send().await?;
    assert_eq!(guess.status, miss.status);
    let names = |answer: &Answer| -> Vec<String> {
        answer.headers.keys().map(ToString::to_string).collect()
    };
    assert_eq!(names(&guess), names(&miss));
    let guess: zettel_api::StoredFile = guess.json()?;
    assert_ne!(guess.id, secret.id);
    stage.db.close().await
}

#[tokio::test]
async fn a_copy_belongs_to_the_other_page() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, pages) = (&stage.world.a, &stage.pages);
    let copy = async |who: &Actor, from, file: zettel_api::FileId, to| {
        let body = json!({ "from_page_id": from, "file_ids": [file] });
        let call = stage.call(who, Method::POST, to, "/copy");
        call.json(body.to_string()).send().await
    };
    let report = stage.bodies.file;
    let copied = copy(&a.member, pages.extended, report, pages.diary).await?;
    let copied = copied.json::<CopiedFileList>()?.items;
    let [copied] = copied.try_into().ok().context("one copy")?;
    assert_eq!(copied.from, report);
    let got = stage
        .download((pages.diary, copied.file.id), "", &[])
        .await?;
    assert_eq!(got.body, stage.bodies.file_content);
    // By the address of the page that it came from there is no such file.
    let elsewhere = stage
        .download((pages.extended, copied.file.id), "", &[])
        .await?;
    assert_eq!(elsewhere.status, StatusCode::NOT_FOUND);
    for (who, from, file, to, status) in [
        (&a.owner, pages.diary, copied.file.id, pages.root, 404),
        (&a.owner, pages.extended, copied.file.id, pages.root, 404),
        (&a.guest, pages.extended, report, pages.extended, 403),
        (&a.owner, pages.extended, report, pages.diary, 404),
        (&a.member, pages.extended, report, pages.trashed, 409),
    ] {
        let refused = copy(who, from, file, to).await?;
        assert_eq!(refused.status.as_u16(), status, "{refused:?}");
    }
    stage.db.close().await
}

#[tokio::test]
async fn a_program_reads_and_writes_as_far_as_its_token_goes() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, page) = (&stage.world.a, stage.pages.root);
    let file = stage.upload(page, "a.png", PNG).await?.id;
    for (scope, may_write) in [(TokenScope::Read, false), (TokenScope::Write, true)] {
        let secret = a.api_token(&stage.db, &a.member, scope).await?;
        let uri = format!("/api/workspaces/{}/pages/{}/files", a.id.0, page.0);
        let as_program = |method, uri: &str| {
            let call = stage.app.call_from_anywhere(method, uri);
            call.header(header::AUTHORIZATION, format!("Bearer {secret}"))
        };
        let got = as_program(Method::GET, &format!("{uri}/{}", file.0))
            .send()
            .await?;
        assert_eq!(got.body, PNG);
        let sent = as_program(Method::POST, &format!("{uri}?name=b.txt"))
            .bytes("x")
            .send()
            .await?;
        let expected = if may_write { 201 } else { 403 };
        assert_eq!(sent.status.as_u16(), expected);
    }
    stage.db.close().await
}
