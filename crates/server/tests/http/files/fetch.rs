//! Files that the server fetches itself. Where it may go is tested in `crates/fetch`, and what makes a file of bytes in
//! `crates/db/tests/db/files`.

use std::net::SocketAddr;

use anyhow::Result;
use axum::http::{Method, StatusCode};
use serde_json::json;
use zettel_api::{ApiErrorCode, ChangeKey, FileKind};
use zettel_fetch_mock::Reply;
use zettel_server::{Config, LinkPreviews};

use super::support::PNG;
use super::web::Web;
use crate::support::{App, config};

const BAD: (u16, ApiErrorCode) = (400, ApiErrorCode::BadRequest);

/// The first line and the headers of an answer that does not say how long it is.
fn endless(headers: &str) -> Vec<u8> {
    format!("HTTP/1.1 200 OK\r\n{headers}\r\n").into_bytes()
}

#[tokio::test]
async fn a_file_is_on_its_page_as_it_is_on_the_web() -> Result<()> {
    let web = Web::new(|path| match path {
        "/pictures/map.png" => Reply::ok("text/html", PNG),
        "/latest" => Reply::to("/files/plan%202.pdf?v=1"),
        "/named" => {
            let head = "content-disposition: attachment; filename*=UTF-8''%C3%9Cbersicht.txt\r\n";
            Reply::Bytes([endless(head), b"hello".to_vec()].concat())
        }
        _ => Reply::ok("application/pdf", b"%PDF-1.7 and so on"),
    })
    .await?;
    let page = web.pages.child;
    let before = web.text(page).await?;
    for (url, called, name, kind, size) in [
        // Whatever its server says, the bytes say what it is.
        (
            "pictures/map.png",
            None,
            "map.png",
            FileKind::Image,
            PNG.len(),
        ),
        ("latest", None, "plan 2.pdf", FileKind::Document, 18),
        // Its server does not say how large it is.
        ("named", None, "Übersicht.txt", FileKind::Document, 5),
        ("named", Some("a/b.txt"), "a_b.txt", FileKind::Document, 5),
    ] {
        let mut body = json!({ "url": format!("http://example.org/{url}") });
        if let Some(called) = called {
            body["name"] = json!(called);
        }
        let file = web.fetched(&body).await?;
        let found = (file.name.as_str(), file.kind, file.size_bytes as usize);
        assert_eq!(found, (name, kind, size), "{url}");
        let sign = if kind == FileKind::Image { "!" } else { "" };
        let start = format!("{sign}[");
        assert!(file.markdown.starts_with(&start), "{}", file.markdown);
        assert!(
            file.markdown
                .contains(&format!("(zettel:file/{})", file.id.0))
        );
        let address = web.address(page, &format!("files/{}", file.id.0));
        let got = web.app.call(Method::GET, &address);
        let got = got.cookie(&web.world.a.member).send().await?;
        assert_eq!(got.body.len(), size, "{url}");
    }
    // Nobody has asked for it to be shown.
    assert_eq!(web.text(page).await?, before);
    // The room of a file whose size nobody knew is that of its bytes, and all others gave theirs back.
    let counted = "SELECT count(*)::text FROM blobs
                    WHERE state <> 'ready' OR (size_bytes = 5 AND charged_bytes % 65536 <> 0) OR charged_bytes > 200000";
    assert_eq!(web.db.texts(counted, &[]).await?, [Some("0".to_owned())]);
    web.close().await
}

/// Each says what is wrong in words, about the field that has to change, and leaves nothing behind.
#[tokio::test]
async fn whoever_asks_hears_why_nothing_came() -> Result<()> {
    let web = Web::new(|path| match path {
        "/gone" => Reply::Bytes(b"HTTP/1.1 404 Not Found\r\n\r\n".to_vec()),
        "/private" => Reply::Bytes(b"HTTP/1.1 403 Forbidden\r\n\r\n".to_vec()),
        "/round" => Reply::to("/round"),
        "/inside" => Reply::to("http://10.0.0.1/a.png"),
        "/half" => Reply::Bytes(b"HTTP/1.1 200 OK\r\ncontent-length: 10\r\n\r\nhalf".to_vec()),
        _ => Reply::Bytes(b"220 mail ESMTP\r\n".to_vec()),
    })
    .await?;
    web.internet
        .name("inside.example.org", &[&["10.0.0.1".parse()?]]);
    let inside: SocketAddr = "10.0.0.1:80".parse()?;
    web.internet.site(inside, |_| Reply::ok("image/png", PNG));
    let (member, page) = (&web.world.a.member, web.pages.child);
    // All at once: an address that comes to nothing takes some seconds, whatever the reason.
    let asked = [
        ("http://example.org/gone", "answered with 404"),
        ("http://example.org/private", "not for everybody"),
        ("http://example.org/round", "without an end"),
        ("http://example.org/inside", "private network"),
        ("http://inside.example.org/", "private network"),
        ("http://127.0.0.1/", "private network"),
        ("http://example.org/half", "stopped coming"),
        ("http://example.org/mail", "nothing answers"),
        ("http://nobody.example.org/", "no server has the name"),
        ("http://example.org:6379/", "usual port"),
    ];
    let answers = asked.map(async |(url, _)| {
        let body = json!({ "url": url, "show": true });
        web.fetch(member, page, &body, ChangeKey::generate()).await
    });
    let answers = futures_util::future::try_join_all(answers).await?;
    for ((url, words), refused) in asked.into_iter().zip(answers) {
        assert_eq!(refused.refused_as()?, BAD, "{url}");
        let error = refused.error()?;
        assert_eq!(error.field.as_deref(), Some("url"), "{url}");
        assert!(error.message.contains(words), "{url}: {}", error.message);
        assert_eq!(error.made, None);
    }
    assert!(!web.internet.connected().contains(&inside));
    assert!(web.files(page).await?.is_empty());
    let left = "SELECT id::text FROM blobs WHERE state = 'uploading'";
    zettel_test_support::until("the room is given back", async || {
        Ok(web.db.texts(left, &[]).await?.is_empty())
    })
    .await?;
    web.close().await
}

/// Whether or not the other server says how large it is.
#[tokio::test]
async fn a_file_is_as_large_as_an_upload_may_be() -> Result<()> {
    const MIB: usize = 1 << 20;
    let web = Web::new(|path| {
        let (kind, size) = path.rsplit_once('/').unwrap();
        let content = vec![7; size.parse().unwrap()];
        match kind {
            "/said" => Reply::ok("application/zip", content),
            _ => Reply::Bytes([endless(""), content].concat()),
        }
    })
    .await?;
    let limit = "UPDATE instance_settings SET max_file_bytes = 3145728";
    web.db.run(limit, &[]).await?;
    let (member, page) = (&web.world.a.member, web.pages.child);
    let fetch = async |kind: &str, size: usize| {
        let body = json!({ "url": format!("http://example.org/{kind}/{size}") });
        web.fetch(member, page, &body, ChangeKey::generate()).await
    };
    for kind in ["said", "unsaid"] {
        for size in [0, MIB, 3 * MIB] {
            let fits = fetch(kind, size).await?;
            assert_eq!(fits.status, StatusCode::CREATED, "{kind} {size}: {fits:?}");
        }
        let too_large = fetch(kind, 3 * MIB + 1).await?;
        let expected = (413, ApiErrorCode::PayloadTooLarge);
        assert_eq!(too_large.refused_as()?, expected, "{kind}");
        assert_eq!(too_large.error()?.field.as_deref(), Some("url"));
    }
    // Room for two MiB more, and no more than that.
    let room = "UPDATE instance_settings SET workspace_quota_bytes = 2097152 +
                       (SELECT sum(charged_bytes) FROM blobs WHERE state = 'ready')";
    zettel_test_support::until("the room of the others is given back", async || {
        let left = "SELECT id::text FROM blobs WHERE state = 'uploading'";
        Ok(web.db.texts(left, &[]).await?.is_empty())
    })
    .await?;
    web.db.run(room, &[]).await?;
    for kind in ["said", "unsaid"] {
        let full = fetch(kind, 2 * MIB + 1).await?;
        let expected = (413, ApiErrorCode::QuotaExceeded);
        assert_eq!(full.refused_as()?, expected, "{kind}");
    }
    zettel_test_support::until("a file fits that needs all of it", async || {
        Ok(fetch("unsaid", 2 * MIB).await?.status == StatusCode::CREATED)
    })
    .await?;
    web.close().await
}

/// It is the same work of the server as for previews, so whoever turns that off has turned off both.
#[tokio::test]
async fn a_server_that_fetches_nothing_says_so() -> Result<()> {
    let web = Web::new(|_| Reply::ok("image/png", PNG)).await?;
    let off = Config {
        link_previews: LinkPreviews::Off,
        ..config()
    };
    let app = App::with_config(&web.db, off);
    let address = web.address(web.pages.child, "files/fetch");
    let body = json!({ "url": "http://example.org/a.png" }).to_string();
    let call = |who| {
        app.call(Method::POST, &address)
            .cookie(who)
            .json(body.clone())
    };
    let refused = call(&web.world.a.member).send().await?;
    assert_eq!(refused.refused_as()?, (403, ApiErrorCode::Forbidden));
    assert!(refused.error()?.message.contains("fetches nothing"));
    // Somebody who may not write there learns nothing of it.
    let stranger = call(&web.world.outsider).send().await?;
    assert_eq!(stranger.refused_as()?, (404, ApiErrorCode::NotFound));
    assert!(web.internet.connected().is_empty());
    web.close().await
}

#[tokio::test]
async fn whoever_may_not_write_has_nothing_fetched() -> Result<()> {
    let web = Web::new(|_| Reply::ok("image/png", PNG)).await?;
    let a = &web.world.a;
    let body = json!({ "url": "http://example.org/a.png" });
    for (who, page, expected) in [
        (&a.guest, web.pages.extended, (403, ApiErrorCode::Forbidden)),
        (&a.guest, web.pages.child, (404, ApiErrorCode::NotFound)),
        (
            &a.member,
            web.pages.trashed,
            (409, ApiErrorCode::PageTrashed),
        ),
    ] {
        let refused = web.fetch(who, page, &body, ChangeKey::generate()).await?;
        assert_eq!(refused.refused_as()?, expected);
    }
    assert!(web.internet.connected().is_empty());
    web.close().await
}
