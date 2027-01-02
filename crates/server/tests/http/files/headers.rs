//! With which headers a file is sent. A wrong one would let somebody's file act in the name of whoever
//! looks at it.

use anyhow::Result;
use axum::http::StatusCode;

use super::support::{PNG, SVG, Stage, header};

const LOCKED: &str = "default-src 'none'; frame-ancestors 'none'; sandbox";
const LOCKED_SVG: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; \
                          font-src data:; frame-ancestors 'none'; sandbox";

/// Names, bytes, the type that is sent, whether it is shown when somebody asks for that, and the policy.
#[tokio::test]
async fn a_file_is_what_its_bytes_say_and_can_do_nothing() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.root;
    let html = b"<!DOCTYPE html><script>alert(document.cookie)</script>".as_slice();
    // Begins like an image, and a browser that guesses would find a page.
    let both = b"GIF89a/*<html><script>alert(1)</script>*/".as_slice();
    for (name, bytes, media, is_shown) in [
        ("a.png", PNG, "image/png", true),
        ("song.mp3", b"ID3 and so on", "audio/mpeg", true),
        (
            "film.webm",
            b"\x1a\x45\xdf\xa3\x42\x82\x84webm",
            "video/webm",
            true,
        ),
        // Sound alone is in the same boxes as a film, and so is what a telephone of Apple takes.
        (
            "memo.m4a",
            b"\0\0\0\x14ftypM4A \0\0\x02\0M4A ",
            "audio/mp4",
            true,
        ),
        (
            "film.mov",
            b"\0\0\0\x14ftypqt  \0\0\x02\0qt  ",
            "video/quicktime",
            true,
        ),
        ("both.html", both, "image/gif", true),
        ("a.svg", SVG, "image/svg+xml", false),
        ("a.pdf", b"%PDF-1.7", "application/pdf", false),
        ("a.zip", b"PK\x03\x04", "application/zip", false),
        // Whatever the name says.
        ("photo.png", html, "application/octet-stream", false),
        ("a.html", html, "application/octet-stream", false),
        ("a.js", b"alert(1)", "application/octet-stream", false),
        ("a.css", b"body{}", "application/octet-stream", false),
        (
            "a.xml",
            b"<?xml version='1.0'?><html xmlns='http://www.w3.org/1999/xhtml'/>",
            "application/octet-stream",
            false,
        ),
        ("empty.png", b"", "application/octet-stream", false),
    ] {
        let file = (page, stage.upload(page, name, bytes).await?.id);
        for (query, asked) in [
            ("?disposition=inline", true),
            ("?disposition=attachment", false),
            ("", false),
        ] {
            let answer = stage.download(file, query, &[]).await?;
            assert_eq!(answer.status, StatusCode::OK);
            assert_eq!(answer.body, bytes);
            assert_eq!(header(&answer, "content-type"), Some(media), "{name}");
            let what = if is_shown && asked {
                "inline"
            } else {
                "attachment"
            };
            let expected = format!("{what}; filename=\"{name}\"; filename*=UTF-8''{name}");
            assert_eq!(header(&answer, "content-disposition"), Some(&*expected));
            let policy = if name == "a.svg" { LOCKED_SVG } else { LOCKED };
            assert_eq!(
                answer
                    .headers
                    .get_all("content-security-policy")
                    .iter()
                    .count(),
                1
            );
            assert_eq!(header(&answer, "content-security-policy"), Some(policy));
            for (header_name, value) in [
                ("x-content-type-options", "nosniff"),
                ("cross-origin-resource-policy", "same-origin"),
                ("cache-control", "private, no-cache"),
                ("accept-ranges", "bytes"),
                ("content-length", &bytes.len().to_string()),
            ] {
                assert_eq!(header(&answer, header_name), Some(value), "{name}");
            }
        }
    }
    stage.db.close().await
}

/// What the client says about the type is not looked at.
#[tokio::test]
async fn the_type_that_the_client_names_does_not_matter() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.root;
    let call = stage.call(
        &stage.world.a.member,
        axum::http::Method::POST,
        page,
        "?name=a.html",
    );
    let sent = call
        .bytes(b"<html>".as_slice())
        .header(axum::http::header::CONTENT_TYPE, "text/html");
    let file: zettel_api::StoredFile = sent.send().await?.json()?;
    let answer = stage
        .download((page, file.id), "?disposition=inline", &[])
        .await?;
    assert_eq!(
        header(&answer, "content-type"),
        Some("application/octet-stream")
    );
    stage.db.close().await
}

#[tokio::test]
async fn a_name_cannot_break_out_of_its_header() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.root;
    let name = "%22%3B%20filename=evil.html%0D%0ASet-Cookie:%20a=b%C3%BC.png";
    let file = stage.upload(page, name, PNG).await?;
    let answer = stage.download((page, file.id), "", &[]).await?;
    assert_eq!(
        header(&answer, "content-disposition"),
        Some(
            "attachment; filename=\"_; filename=evil.html__Set-Cookie: a=b_.png\"; \
             filename*=UTF-8''%22%3B%20filename%3Devil.html__Set-Cookie%3A%20a%3Db%C3%BC.png"
        )
    );
    assert_eq!(header(&answer, "set-cookie"), None);
    stage.db.close().await
}

/// It would have another length and another `ETag` than its parts.
#[tokio::test]
async fn a_file_is_not_compressed() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.root;
    let large = [SVG, &[b' '; 5000]].concat();
    let file = stage.upload(page, "a.svg", &large).await?;
    let accept = [(axum::http::header::ACCEPT_ENCODING, "gzip, br")];
    let answer = stage.download((page, file.id), "", &accept).await?;
    assert_eq!(header(&answer, "content-encoding"), None);
    assert_eq!(answer.body, large);
    stage.db.close().await
}
