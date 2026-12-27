//! The `zettel` binary: reads config from the environment and serves the router.
//!
//! `zettel reset-link <email>` prints a link to choose a new password with, and does not start a
//! server. It is the way back in for an admin who is locked out.
//!
//! `zettel sso-move-issuer <old> <new>` keeps people connected to a sign-in provider whose address has
//! changed. Both are written exactly as `ZETTEL_OIDC_ISSUER` was and is.
//!
//! `zettel verify [--workspace <address>]` opens every page and reads every file, beside a running server or on a
//! restored backup, and changes nothing. It ends with 0 if all is well, 1 if something is damaged, and 2 if it
//! could not look or nobody has ever used the database.
//!
//! `zettel migrate` brings the database up to date without starting a server, as each start does. It is for a
//! backup from an older version, before it is looked at.
//!
//! `zettel health` asks the server on this machine whether it answers, for the health check of a container.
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
//! - `ZETTEL_MEMORY` — how much memory the server may use, e.g. `2GiB` (default: the limit of its container, or
//!   what the machine has). Open pages take their part of it.
//! - `ZETTEL_PASSWORD_SIGN_IN` — whose password signs them in: `everyone` (default) or `admins`.
//! - `ZETTEL_MCP` — whether AI clients can connect at `/api/mcp`: `on` (default) or `off`.
//! - `ZETTEL_CACHE_DIR` — where the search indexes are (default: `zettel` in the system's folder for temporary
//!   files). It is made for this server alone, and needs no backup: what is missing is made again.
//! - `RUST_LOG` — tracing filter (default `info`; the MCP library is silent unless `rmcp` is named).
//!
//! A variable that cannot be read stops the server at startup. An empty one counts as unset.

mod cleanup;
mod cli;
mod open_files;
mod serve;
mod stall;
mod writer;

use std::ffi::OsString;
use std::io::Write as _;
use std::pin::pin;
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context as _, bail, ensure};
use tokio::net::TcpListener;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use zettel_api::{EmailAddress, ResetToken, SetupToken};
use zettel_db::body::Started;
use zettel_db::{Db, ResetIssuer, SecretHash, SetupState};
use zettel_server::auth::random_bytes;
use zettel_server::collab::WriterDb;
use zettel_server::sso::SsoConfig;
use zettel_server::{AppState, Collab, Config, Cpu, PublicUrl, Search, log_filter_from_env};

use crate::serve::Patience;

const USAGE: &str = "usage: zettel, to start the server, or zettel reset-link <email>, \
                     or zettel sso-move-issuer <old> <new>, or zettel verify, or zettel migrate, or zettel health";

/// How long the database has to finish once nobody is served any more. Together with [`Patience::DEFAULT`]
/// that is less than the 10 seconds that Docker waits.
const CLOSE_LIMIT: Duration = Duration::from_millis(1500);

/// How long the search index has to finish what it is doing.
const SEARCH_LIMIT: Duration = Duration::from_millis(700);

/// How long work that nobody waits for may go on after that. It is work on search indexes, which joins files or
/// writes what the next server finds missing.
const WORK_LIMIT: Duration = Duration::from_millis(300);

/// What the binary is asked to do.
enum Command {
    Serve,
    ResetLink(EmailAddress),
    MoveIssuer {
        old: String,
        new: String,
    },
    /// Reads its own arguments, because a wrong one is not to end as if something were damaged.
    Verify(Vec<String>),
    Migrate,
    Health,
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
            [command, arguments @ ..] if command == "verify" => {
                Ok(Self::Verify(arguments.to_vec()))
            }
            [command] if command == "migrate" => Ok(Self::Migrate),
            [command] if command == "health" => Ok(Self::Health),
            _ => bail!(USAGE),
        }
    }
}

fn main() -> anyhow::Result<ExitCode> {
    let runtime = tokio::runtime::Runtime::new()?;
    let done = runtime.block_on(run());
    runtime.shutdown_timeout(WORK_LIMIT);
    done
}

async fn run() -> anyhow::Result<ExitCode> {
    match Command::read(std::env::args_os().skip(1))? {
        Command::Serve => {
            let log = tracing_subscriber::fmt().with_env_filter(log_filter_from_env()?);
            log.init();
            run_server().await?;
        }
        Command::ResetLink(email) => {
            log_to_stderr()?;
            print_reset_link(&email).await?;
        }
        Command::MoveIssuer { old, new } => {
            log_to_stderr()?;
            move_issuer(&old, &new).await?;
        }
        // This one and the next two say in their own words how it went, without a log.
        Command::Migrate => {
            connect(&Config::from_env()?).await?.close().await;
            writeln!(std::io::stdout(), "The database is up to date.")?;
        }
        Command::Verify(arguments) => return Ok(cli::verify::run(&arguments).await),
        Command::Health => cli::health::run().await?,
    }
    Ok(ExitCode::SUCCESS)
}

/// For a command whose answer is on stdout.
fn log_to_stderr() -> anyhow::Result<()> {
    let log = tracing_subscriber::fmt().with_env_filter(log_filter_from_env()?);
    log.with_writer(std::io::stderr).init();
    Ok(())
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

async fn run_server() -> anyhow::Result<()> {
    // Before anything else: until then the signal kills the process, whatever it is doing.
    let mut stop = pin!(listen_for_stop()?);
    let started = tokio::select! {
        () = &mut stop => return Ok(()),
        started = start() => started?,
    };
    let Ready {
        listener,
        config,
        started: Started { db, lock, writer },
    } = started;
    let mib = config.memory.bytes() >> 20;
    tracing::info!(mib, "memory that this server may use");
    let store = WriterDb::new(db.clone(), writer.clone());
    let cpu = Cpu::default();
    let collab = Collab::new(store, cpu.clone(), config.memory);
    open_files::allow_many();
    let search = Search::new(db.clone(), cpu, config.cache_dir.clone(), &collab);
    search.begin();
    let state = AppState::new(db.clone(), config)
        .with_collab(collab.clone())
        .with_search(search.clone());
    let app = zettel_server::router(state.clone());
    let mut jobs = JoinSet::new();
    jobs.spawn(cleanup::run(db.clone(), state.shutdown().clone()));
    jobs.spawn(zettel_server::keep_token_reads(state.clone()));
    // Until the last save.
    let has_saved = CancellationToken::new();
    let mut keeping = JoinSet::new();
    keeping.spawn(writer::keep(
        lock,
        writer,
        collab.clone(),
        has_saved.clone(),
    ));
    let mut is_replaced = false;
    let stop = async {
        tokio::select! {
            () = stop => {}
            () = collab.replaced() => is_replaced = true,
        }
    };
    serve::serve(listener, app, &state, Patience::DEFAULT, stop).await?;
    let the_rest = async {
        has_saved.cancel();
        // It goes last: the next server begins when it is free.
        let lock = keeping.join_next().await;
        // What it still does with its files can be left at any point, and may take several seconds.
        if tokio::time::timeout(SEARCH_LIMIT, search.stop())
            .await
            .is_err()
        {
            tracing::debug!("the search index is left as it was stored last");
        }
        while jobs.join_next().await.is_some() {}
        state.store_token_reads().await;
        db.close().await;
        drop(lock);
    };
    if tokio::time::timeout(CLOSE_LIMIT, the_rest).await.is_err() {
        tracing::warn!("the database did not finish in time and is cut off");
    }
    ensure!(!is_replaced, "another server has taken over");
    Ok(())
}

/// What there is before the first request.
struct Ready {
    listener: TcpListener,
    config: Config,
    started: Started,
}

/// Everything before the first request. It can be given up at any point: what a transaction has not
/// committed is undone, migrations included.
async fn start() -> anyhow::Result<Ready> {
    let config = Config::from_env()?;
    let addr = config.bind;
    let started = zettel_db::body::start(config.database_url.expose()).await?;
    tracing::info!("database connected and migrated");
    settle_sso(&started.db, &config).await?;
    print_setup_link(&started.db, &config.public_url).await?;

    let listener = serve::listen(addr).with_context(|| format!("binding {addr}"))?;
    // The address with its port, which is chosen now if the setting says 0.
    tracing::info!(addr = %listener.local_addr()?, "listening");
    Ok(Ready {
        listener,
        config,
        started,
    })
}

/// Starts to listen for Ctrl-C and SIGTERM (what container runtimes send) at once. What it returns is
/// ready when one of them arrives, or has arrived since.
#[cfg(unix)]
fn listen_for_stop() -> anyhow::Result<impl Future<Output = ()>> {
    use tokio::signal::unix::{SignalKind, signal};

    let mut interrupt = signal(SignalKind::interrupt()).context("listening for Ctrl-C")?;
    let mut terminate = signal(SignalKind::terminate()).context("listening for SIGTERM")?;
    Ok(async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = terminate.recv() => {}
        }
        tracing::info!("shutting down");
    })
}

/// Listens for Ctrl-C.
#[cfg(windows)]
fn listen_for_stop() -> anyhow::Result<impl Future<Output = ()>> {
    let mut interrupt = tokio::signal::windows::ctrl_c().context("listening for Ctrl-C")?;
    Ok(async move {
        interrupt.recv().await;
        tracing::info!("shutting down");
    })
}
