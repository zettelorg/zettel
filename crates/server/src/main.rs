//! The `zettel` binary: reads config from the environment and serves the router.
//!
//! - `DATABASE_URL` — Postgres connection URL (required), e.g.
//!   `postgres://zettel:secret@localhost:5432/zettel`. Pending migrations are applied
//!   on startup.
//! - `ZETTEL_BIND` — listen address (default `127.0.0.1:8080`).
//! - `ZETTEL_PUBLIC_URL` — how browsers reach the server, e.g. `https://notes.example.org`
//!   (default: `http://` and the listen address). Links and the cross-site check use it.
//! - `ZETTEL_TRUSTED_PROXIES` — comma-separated ranges, e.g. `10.0.0.0/8`, of the proxies whose
//!   `X-Forwarded-For` is believed (default: none).
//! - `ZETTEL_OIDC_ISSUER`, `ZETTEL_OIDC_CLIENT_ID` and `ZETTEL_OIDC_CLIENT_SECRET` (or `…_FILE`) —
//!   sign-in through an OpenID Connect provider (default: none). It needs `ZETTEL_PUBLIC_URL` with
//!   HTTPS, except on this machine. README.md lists the rest of `ZETTEL_OIDC_…`.
//! - `ZETTEL_PASSWORD_SIGN_IN` — whose password signs them in: `everyone` (default) or `admins`.
//! - `RUST_LOG` — tracing filter (default `info`).
//!
//! A variable that cannot be read stops the server at startup. An empty one counts as unset.

use std::net::SocketAddr;

use anyhow::Context as _;
use zettel_server::{AppState, Config, log_filter_from_env};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(log_filter_from_env()?)
        .init();

    let config = Config::from_env()?;
    let addr = config.bind;
    let db = zettel_db::connect_and_migrate(config.database_url.expose()).await?;
    tracing::info!("database connected and migrated");

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("binding {addr}"))?;
    tracing::info!(%addr, "listening");

    let state = AppState::new(db.clone(), config);
    let stopping = state.shutdown().clone();
    let app = zettel_server::router(state);
    axum::serve(
        listener,
        // The address of whoever connects, for sessions and limits.
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        shutdown_signal().await;
        stopping.cancel();
    })
    .await
    .context("server error")?;
    db.close().await;
    Ok(())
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
