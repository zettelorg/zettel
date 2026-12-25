//! End-to-end tests: the real router served by `axum::serve` on a real socket
//! (127.0.0.1, an ephemeral port), driven over HTTP by `reqwest`, backed by a
//! per-test Postgres clone. Unlike `tests/api.rs` this goes through hyper's
//! HTTP/1 stack, content-type negotiation and connection handling.

use anyhow::{Context as _, Result};
use reqwest::StatusCode;
use reqwest::header::{ACCEPT_ENCODING, CONTENT_ENCODING};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinSet;
use zettel_api::{Health, HealthStatus, Item, NewItem};
use zettel_db::Db;
use zettel_server::AppState;
use zettel_test_support::TestDb;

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
        let app = zettel_server::router(AppState::new(Db::from_pool(db.pool().clone())));
        let (shutdown, signal) = oneshot::channel::<()>();
        let mut tasks = JoinSet::new();
        tasks.spawn(async move {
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
async fn items_round_trip_over_http() -> Result<()> {
    let server = Server::start().await?;
    let items = server.url("/api/items");

    let listed: Vec<Item> = server.client.get(&items).send().await?.json().await?;
    assert!(listed.is_empty());

    let new = NewItem {
        name: "  over the wire ".to_owned().try_into()?,
    };
    let response = server.client.post(&items).json(&new).send().await?;
    assert_eq!(response.status(), StatusCode::CREATED);
    let created: Item = response.json().await?;
    assert_eq!(created.name.as_str(), "over the wire");

    let listed: Vec<Item> = server.client.get(&items).send().await?.json().await?;
    assert_eq!(listed, vec![created]);

    let response = server
        .client
        .post(&items)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(r#"{"name":""}"#)
        .send()
        .await?;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert!(response.text().await?.contains("must not be empty"));

    // A body without the JSON content type is a client error too.
    let response = server
        .client
        .post(&items)
        .body(r#"{"name":"x"}"#)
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
