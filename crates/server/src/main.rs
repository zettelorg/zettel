//! The `zettel` binary: reads config from the environment and serves the router.
//!
//! `zettel reset-link <email>` prints a link to choose a new password with, and does not start a
//! server. It is the way back in for an admin who is locked out.
//!
//! `zettel sso-move-issuer <old> <new>` keeps people connected to a sign-in provider whose address has
//! changed. Both are written exactly as `ZETTEL_OIDC_ISSUER` was and is.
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

use std::ffi::OsString;
use std::io::Write as _;
use std::net::SocketAddr;

use anyhow::{Context as _, bail, ensure};
use zettel_api::{EmailAddress, ResetToken, SetupToken};
use zettel_db::{Db, ResetIssuer, SecretHash, SetupState};
use zettel_server::auth::random_bytes;
use zettel_server::sso::SsoConfig;
use zettel_server::{AppState, Config, PublicUrl, log_filter_from_env};

const USAGE: &str = "usage: zettel, to start the server, or zettel reset-link <email>, \
                     or zettel sso-move-issuer <old> <new>";

/// What the binary is asked to do.
enum Command {
    Serve,
    ResetLink(EmailAddress),
    MoveIssuer { old: String, new: String },
}

impl Command {
    /// Reads the arguments, without the name of the binary.
    fn read(arguments: impl Iterator<Item = OsString>) -> anyhow::Result<Self> {
        let arguments: Vec<String> = arguments
            .map(|argument| argument.into_string().ok().context(USAGE))
            .collect::<Result<_, _>>()?;
        match &arguments[..] {
            [] => Ok(Self::Serve),
            [command, email] if command == "reset-link" => {
                Ok(Self::ResetLink(email.clone().try_into()?))
            }
            [command, old, new] if command == "sso-move-issuer" => Ok(Self::MoveIssuer {
                old: old.clone(),
                new: new.clone(),
            }),
            _ => bail!(USAGE),
        }
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let command = Command::read(std::env::args_os().skip(1))?;
    let log = tracing_subscriber::fmt().with_env_filter(log_filter_from_env()?);
    match command {
        Command::Serve => {
            log.init();
            serve().await
        }
        Command::ResetLink(email) => {
            // Only the link goes to stdout.
            log.with_writer(std::io::stderr).init();
            print_reset_link(&email).await
        }
        Command::MoveIssuer { old, new } => {
            log.with_writer(std::io::stderr).init();
            move_issuer(&old, &new).await
        }
    }
}

async fn connect(config: &Config) -> anyhow::Result<Db> {
    let db = zettel_db::connect_and_migrate(config.database_url.expose()).await?;
    tracing::info!("database connected and migrated");
    Ok(db)
}

async fn print_reset_link(email: &EmailAddress) -> anyhow::Result<()> {
    let config = Config::from_env()?;
    let db = connect(&config).await?;
    let token = ResetToken::from_bytes(&random_bytes()?);
    let by = ResetIssuer::CommandLine(email);
    db.create_reset(by, &SecretHash::of(&token)).await?;
    db.close().await;
    let link = config
        .public_url
        .link(&format!("/reset#{}", token.expose()));
    writeln!(std::io::stdout(), "{link}")?;
    Ok(())
}

/// Moving nobody is a failure: most likely, a `/` at the end is missing. So is moving anywhere but to the
/// provider in the settings: the next start would end every session that began there, and nobody could
/// sign in through it.
async fn move_issuer(old: &str, new: &str) -> anyhow::Result<()> {
    let config = Config::from_env()?;
    let set = config.sso.as_ref().map(|sso| sso.issuer.as_str());
    ensure!(
        set == Some(new),
        "{new:?} is not ZETTEL_OIDC_ISSUER, which is {}. Set it to the new address first, exactly as \
         the provider writes it",
        set.unwrap_or("not set")
    );
    let db = connect(&config).await?;
    let moved = db.move_issuer(old, new).await?;
    db.close().await;
    ensure!(moved > 0, "nobody is connected under {old:?}");
    writeln!(std::io::stdout(), "Accounts moved to {new}: {moved}")?;
    Ok(())
}

/// Shows the first visitor's link while nobody has claimed the server. Not through the log, where
/// `RUST_LOG` could hide it.
async fn print_setup_link(db: &Db, public_url: &PublicUrl) -> anyhow::Result<()> {
    let token = SetupToken::from_bytes(&random_bytes()?);
    match db.replace_setup_token(&SecretHash::of(&token)).await? {
        SetupState::Claimed => {}
        SetupState::Unclaimed => {
            let link = public_url.link(&format!("/setup#{}", token.expose()));
            writeln!(std::io::stderr(), "Set up Zettel: {link}")?;
        }
    }
    Ok(())
}

/// Ends what the settings no longer allow, before anybody can use it.
async fn settle_sso(db: &Db, config: &Config) -> anyhow::Result<()> {
    let provider = config.sso.as_ref().map(SsoConfig::provider);
    let stranded = db.settle_sso(provider, config.password_sign_in).await?;
    if !stranded.is_empty() {
        tracing::warn!(
            accounts = stranded.len(),
            "some accounts cannot sign in: ZETTEL_PASSWORD_SIGN_IN does not accept their password, \
             and they are not connected to the provider. An admin finds them on /admin/sso"
        );
    }
    Ok(())
}

async fn serve() -> anyhow::Result<()> {
    let config = Config::from_env()?;
    let addr = config.bind;
    let db = connect(&config).await?;
    settle_sso(&db, &config).await?;
    print_setup_link(&db, &config.public_url).await?;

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
