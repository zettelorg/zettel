//! The `zettel` binary: reads config from the environment and serves the router.
//!
//! - `DATABASE_URL` — Postgres connection URL (required), e.g.
//!   `postgres://zettel:secret@localhost:5432/zettel`. Pending migrations are applied
//!   on startup.
//! - `ZETTEL_BIND` — listen address (default `127.0.0.1:8080`).
//! - `RUST_LOG` — tracing filter (default `info`).

use std::net::SocketAddr;

use anyhow::Context as _;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let bind =
        std::env::var("ZETTEL_BIND").unwrap_or_else(|_| zettel_server::DEFAULT_BIND.to_owned());
    let addr: SocketAddr = bind
        .parse()
        .with_context(|| format!("ZETTEL_BIND={bind:?} is not a socket address"))?;

    let database_url = std::env::var("DATABASE_URL").context(
        "DATABASE_URL must be set to a Postgres URL, e.g. postgres://user:pass@localhost/zettel",
    )?;
    let db = zettel_server::connect_and_migrate(&database_url).await?;
    tracing::info!("database connected and migrated");

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("binding {addr}"))?;
    tracing::info!(%addr, "listening");

    axum::serve(
        listener,
        zettel_server::router(zettel_server::AppState::new(db)),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await
    .context("server error")
}

/// Resolves on Ctrl-C or, on Unix, SIGTERM (what container runtimes send).
async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(error) = tokio::signal::ctrl_c().await {
            tracing::error!(%error, "cannot listen for Ctrl-C");
            std::future::pending::<()>().await;
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(error) => {
                tracing::error!(%error, "cannot listen for SIGTERM");
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
    }
    tracing::info!("shutting down");
}
