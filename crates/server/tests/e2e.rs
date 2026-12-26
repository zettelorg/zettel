//! End-to-end tests: the real router served by `axum::serve` on a real socket
//! (127.0.0.1, an ephemeral port), driven over HTTP by `reqwest`, backed by a
//! per-test Postgres clone. Unlike `tests/http/` this goes through hyper's
//! HTTP/1 stack, content-type negotiation and connection handling.

use std::net::SocketAddr;
use std::time::Duration;

use anyhow::{Context as _, Result};
use reqwest::StatusCode;
use reqwest::header::{ACCEPT_ENCODING, CONTENT_ENCODING, COOKIE};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinSet;
use zettel_api::{Health, HealthStatus, InstanceRole, SessionState};
use zettel_db::Db;
use zettel_server::{AppState, Config};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::Actor;

/// A running server plus everything needed to shut it down cleanly.
struct Server {
    base: String,
    client: reqwest::Client,
    shutdown: oneshot::Sender<()>,
    /// Holds the one task that serves; dropping it (a failed test) aborts it.
    tasks: JoinSet<std::io::Result<()>>,
    db: TestDb,
}

impl Server {
    async fn start() -> Result<Self> {
        let db = TestDb::new().await?;
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let base = format!("http://{}", listener.local_addr()?);
        let app = zettel_server::router(AppState::new(
            Db::from_pool(db.pool().clone()),
            Config::for_tests(),
        ));
        let (shutdown, signal) = oneshot::channel::<()>();
        let mut tasks = JoinSet::new();
        tasks.spawn(async move {
            let app = app.into_make_service_with_connect_info::<SocketAddr>();
            axum::serve(listener, app)
                .with_graceful_shutdown(async {
                    // A dropped sender also means "stop".
                    let _ = signal.await;
                })
                .await
        });
        Ok(Self {
            base,
            client: reqwest::Client::new(),
            shutdown,
            tasks,
            db,
        })
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    /// Graceful shutdown, then drop the database.
    async fn stop(mut self) -> Result<()> {
        let _ = self.shutdown.send(());
        self.tasks
            .join_next()
            .await
            .context("the server task is missing")???;
        self.db.close().await
    }
}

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

/// Runs the real binary, which must give up before it looks for a database: none is there.
#[cfg(unix)]
#[tokio::test]
async fn a_setting_that_cannot_be_read_stops_the_server_and_is_named() -> Result<()> {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt as _;

    let latin1 = OsStr::from_bytes(b"127.0.0.1:80\xe9");
    for (name, value) in [
        ("RUST_LOG", OsStr::new("zettel=loud")),
        ("RUST_LOG", latin1),
        ("ZETTEL_BIND", latin1),
        ("ZETTEL_PUBLIC_URL", latin1),
    ] {
        let run = tokio::process::Command::new(env!("CARGO_BIN_EXE_zettel"))
            .env_clear()
            .env("DATABASE_URL", "postgres://nobody:hunter2@127.0.0.1:1/none")
            .env(name, value)
            .kill_on_drop(true)
            .output();
        let output = tokio::time::timeout(Duration::from_secs(5), run)
            .await
            .with_context(|| format!("{name}={value:?} did not stop the server"))??;
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{name}: {said}");
        assert!(said.contains(name), "{name}: {said}");
        assert!(!said.contains("hunter2"), "{said}");
    }
    Ok(())
}
