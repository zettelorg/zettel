//! End-to-end tests: the real router served by `axum::serve` on a real socket
//! (127.0.0.1, an ephemeral port), driven over HTTP by `reqwest`, backed by a
//! per-test Postgres clone. Unlike `tests/http/` this goes through hyper's
//! HTTP/1 stack, content-type negotiation and connection handling.

use anyhow::Result;
use reqwest::StatusCode;
use reqwest::header::{ACCEPT_ENCODING, CONTENT_ENCODING, COOKIE};
use zettel_api::{Health, HealthStatus, InstanceRole, SessionState};
use zettel_test_support::fixtures::Actor;

#[path = "support/server.rs"]
mod server;

use server::Server;

#[tokio::test]
async fn health_is_ok_over_http() -> Result<()> {
    let server = Server::start().await?;
    let response = server.client.get(server.url("/api/health")).send().await?;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .map(|v| v.as_bytes()),
        Some(&b"application/json"[..])
    );
    assert_eq!(response.json::<Health>().await?.status, HealthStatus::Ok);
    server.stop().await
}

#[tokio::test]
async fn a_session_is_recognized_over_http_and_its_address_kept() -> Result<()> {
    let server = Server::start().await?;
    let ana = Actor::create(server.db.pool(), "Ana", InstanceRole::User).await?;
    let idle = "UPDATE sessions SET last_seen_at = now() - interval '1 hour'";
    server.db.run(idle, &[]).await?;
    let session = server.client.get(server.url("/api/session"));
    let response = session
        .header(COOKIE, ana.cookie())
        .header("x-forwarded-for", "203.0.113.7")
        .send()
        .await?;
    let state: SessionState = response.json().await?;
    assert!(
        matches!(state, SessionState::Authenticated { .. }),
        "{state:?}"
    );
    // Written down after the answer.
    let mut ips = vec![None];
    while ips == [None] {
        ips = server
            .db
            .texts("SELECT host(ip) FROM sessions", &[])
            .await?;
    }
    assert_eq!(ips, [Some("127.0.0.1".to_owned())], "no proxy is trusted");

    // A body without the JSON content type is a client error.
    let response = server
        .client
        .patch(server.url("/api/me"))
        .header(COOKIE, ana.cookie())
        .header("sec-fetch-site", "same-origin")
        .body(r#"{"display_name":"x"}"#)
        .send()
        .await?;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    server.stop().await
}

#[tokio::test]
async fn a_compressed_response_decodes_to_the_same_document() -> Result<()> {
    let server = Server::start().await?;
    let url = server.url("/api/openapi.json");
    let builder = || reqwest::Client::builder().no_brotli().no_gzip();

    let plain = builder().build()?.get(&url).send().await?;
    assert_eq!(plain.headers().get(CONTENT_ENCODING), None);
    let plain = plain.bytes().await?;

    // reqwest asks for the one encoding it is allowed, checks and decodes it.
    for client in [builder().brotli(true), builder().gzip(true)] {
        let decoded = client.build()?.get(&url).send().await?.bytes().await?;
        assert_eq!(decoded, plain);
    }

    // Asking by hand turns the decoding off and shows what was sent.
    for encoding in ["br", "gzip"] {
        let sent = builder()
            .build()?
            .get(&url)
            .header(ACCEPT_ENCODING, encoding)
            .send()
            .await?;
        assert_eq!(
            sent.headers().get(CONTENT_ENCODING).map(|v| v.as_bytes()),
            Some(encoding.as_bytes())
        );
        assert!(sent.bytes().await?.len() < plain.len() / 2, "{encoding}");
    }
    server.stop().await
}

#[tokio::test]
async fn openapi_document_is_served_over_http() -> Result<()> {
    let server = Server::start().await?;
    let response = server
        .client
        .get(server.url("/api/openapi.json"))
        .send()
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let served: serde_json::Value = response.json().await?;
    let generated: serde_json::Value = serde_json::from_str(&zettel_server::openapi_json()?)?;
    assert_eq!(served, generated);

    let docs = server.client.get(server.url("/api/docs/")).send().await?;
    assert_eq!(docs.status(), StatusCode::OK);

    let missing = server.client.get(server.url("/api/nope")).send().await?;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    server.stop().await
}
