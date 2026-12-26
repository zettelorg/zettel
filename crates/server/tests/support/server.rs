//! The real router on a real socket, with a database of its own.

use std::net::SocketAddr;

use anyhow::{Context as _, Result};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinSet;
use zettel_db::Db;
use zettel_server::{AppState, Config};
use zettel_test_support::TestDb;

/// A running server plus everything needed to shut it down cleanly.
pub(crate) struct Server {
    pub(crate) base: String,
    pub(crate) client: reqwest::Client,
    shutdown: oneshot::Sender<()>,
    /// Holds the one task that serves; dropping it (a failed test) aborts it.
    tasks: JoinSet<std::io::Result<()>>,
    pub(crate) db: TestDb,
}

impl Server {
    pub(crate) async fn start() -> Result<Self> {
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

    pub(crate) fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    /// Graceful shutdown, then drop the database.
    pub(crate) async fn stop(mut self) -> Result<()> {
        let _ = self.shutdown.send(());
        self.tasks
            .join_next()
            .await
            .context("the server task is missing")???;
        self.db.close().await
    }
}
