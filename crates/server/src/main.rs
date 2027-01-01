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
//! `zettel --help` says which of these there are, and `zettel --version` which version this is.
//!
//! `docs/configuration.md` has every variable that these read, with its default. Pending migrations are applied at
//! the start, and by `zettel migrate` alone of the commands.
//!
//! A variable that cannot be read stops the server at startup. An empty one counts as unset.

mod cleanup;
mod cli;
mod one_thread;
mod open_files;
mod serve;
mod stall;
mod writer;

use std::ffi::OsString;
use std::io::{IsTerminal, Write};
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
use zettel_server::sso::{SsoConfig, run_sso_questions};
use zettel_server::{
    AppState, Collab, Config, Cpu, Meaning, MeaningPlan, ModelSource, PublicUrl, SealAgain, Search,
    VERSION, follow_the_list, log_filter_from_env, read_pages_again, run_imports, run_previews,
    run_public_links, run_sealing, settle_secret_keys, tell_of_mentions,
};

use crate::serve::Patience;

const USAGE: &str = "usage: zettel, to start the server, or zettel reset-link <email>, \
                     or zettel sso-move-issuer <old> <new>, or zettel verify, or zettel migrate, or zettel health, \
                     or zettel --version";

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
    /// Something to say, and nothing to do.
    Say(String),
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
            [option] if option == "--help" || option == "-h" => Ok(Self::Say(USAGE.to_owned())),
            [option] if option == "--version" => Ok(Self::Say(format!("zettel {VERSION}"))),
            _ => bail!(USAGE),
        }
    }
}

fn main() -> anyhow::Result<ExitCode> {
    one_thread::begin_again_with_one()?;
    let runtime = tokio::runtime::Runtime::new()?;
    let done = runtime.block_on(run());
    runtime.shutdown_timeout(WORK_LIMIT);
    done
}

async fn run() -> anyhow::Result<ExitCode> {
    match Command::read(std::env::args_os().skip(1))? {
        Command::Serve => {
            write_log(std::io::stdout)?;
            run_server().await?;
        }
        Command::ResetLink(email) => {
            write_log(std::io::stderr)?;
            print_reset_link(&email).await?;
        }
        Command::MoveIssuer { old, new } => {
            write_log(std::io::stderr)?;
            move_issuer(&old, &new).await?;
        }
        // With a log, as the start of a server has: it waits for a server that is stopping, and says so.
        Command::Migrate => {
            write_log(std::io::stderr)?;
            let url = Config::database_url_from_env()?;
            zettel_db::body::migrate(url.expose()).await?;
            writeln!(std::io::stdout(), "The database is up to date.")?;
        }
        // These say in their own words how it went, without a log.
        Command::Verify(arguments) => return Ok(cli::verify::run(&arguments).await),
        Command::Health => cli::health::run().await?,
        Command::Say(text) => writeln!(std::io::stdout(), "{text}")?,
    }
    Ok(ExitCode::SUCCESS)
}

/// Writes the log to `output`: stdout for the server, and stderr for a command whose answer is on stdout. Colors are for
/// somebody who sits at a terminal, and in a file would only be in the way. There `NO_COLOR` turns them off.
///
/// Whatever reads the log can go away before the server does: `docker logs`, a pipe, the log driver at the end of a
/// container. A line that nobody takes is lost, and is no reason to stop. The library would say so with `eprintln!`, which
/// panics when stderr is gone as well, and a panic while another one ends a task aborts the process in the middle of its last
/// saves.
fn write_log<W: Write + IsTerminal + 'static>(output: fn() -> W) -> anyhow::Result<()> {
    let log = tracing_subscriber::fmt().with_env_filter(log_filter_from_env()?);
    let log = log.with_writer(output).log_internal_errors(false);
    if output().is_terminal() {
        log.init();
    } else {
        log.with_ansi(false).init();
    }
    Ok(())
}

/// For a command that changes accounts.
async fn connect(config: &Config) -> anyhow::Result<Db> {
    zettel_db::connect_to_change(config.database_url.expose()).await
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
        to_seal,
    } = started;
    let mib = config.memory.bytes() >> 20;
    tracing::info!(mib, "memory that this server may use");
    // Before the open pages get theirs.
    let plan = MeaningPlan::of(&config);
    let store = WriterDb::new(db.clone(), writer.clone());
    let cpu = Cpu::default();
    let collab = Collab::beside_meaning(store, cpu.clone(), config.memory, &plan);
    open_files::allow_many();
    let search = Search::new(db.clone(), cpu.clone(), config.cache_dir.clone(), &collab);
    search.begin();
    let meaning = begin_meaning(&db, &cpu, plan);
    let state = AppState::new(db.clone(), config)
        .with_collab(collab.clone())
        .with_search(search.clone());
    let state = match &meaning {
        Some(meaning) => state.with_meaning(meaning.clone()),
        None => state,
    };
    let app = zettel_server::router(state.clone());
    let mut jobs = JoinSet::new();
    jobs.spawn(cleanup::run(db.clone(), state.shutdown().clone()));
    jobs.spawn(zettel_server::keep_token_reads(state.clone()));
    let stopping = state.shutdown().clone();
    jobs.spawn(run_imports(state.clone(), writer.clone(), cpu, stopping));
    jobs.spawn(run_previews(state.clone(), state.shutdown().clone()));
    jobs.spawn(read_pages_again(db.clone(), state.shutdown().clone()));
    jobs.spawn(run_public_links(db.clone(), state.shutdown().clone()));
    jobs.spawn(tell_of_mentions(db.clone(), state.shutdown().clone()));
    jobs.spawn(run_sso_questions(state.clone(), state.shutdown().clone()));
    jobs.spawn(follow_the_list(state.clone(), state.shutdown().clone()));
    if let Some(to_seal) = to_seal {
        jobs.spawn(run_sealing(db.clone(), to_seal, state.shutdown().clone()));
    }
    // Until the last save.
    let has_saved = CancellationToken::new();
    let mut keeping = JoinSet::new();
    keeping.spawn(writer::keep(
        (db.clone(), lock),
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
        if let Some(meaning) = meaning {
            meaning.stop().await;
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

/// Has a model read what is on the pages, if the settings say so.
fn begin_meaning(db: &Db, cpu: &Cpu, plan: MeaningPlan) -> Option<Meaning> {
    match plan {
        MeaningPlan::Off => None,
        MeaningPlan::On { room, folder } => {
            let meaning = Meaning::new(db.clone(), cpu.clone(), &room);
            meaning.begin(ModelSource::Folder(folder));
            Some(meaning)
        }
    }
}

/// What there is before the first request.
struct Ready {
    listener: TcpListener,
    config: Config,
    started: Started,
    /// What another secret key has sealed.
    to_seal: Option<SealAgain>,
}

/// Everything before the first request. It can be given up at any point: what a transaction has not
/// committed is undone, migrations included.
async fn start() -> anyhow::Result<Ready> {
    let config = Config::from_env()?;
    let addr = config.bind;
    let started = zettel_db::body::start(config.database_url.expose()).await?;
    tracing::info!("database connected and migrated");
    // Before anything is written: a wrong old key changes nothing.
    let to_seal = settle_secret_keys(&started.db, config.secret_key.as_ref()).await?;
    settle_sso(&started.db, &config).await?;
    print_setup_link(&started.db, &config.public_url).await?;
    // This is the only server on the database, so nobody is answering a question that is stored as running.
    let interrupted = started.db.interrupt_ai_turns().await?;
    if interrupted > 0 {
        tracing::info!(
            interrupted,
            "questions to the assistant that the last server stopped in"
        );
    }

    let listener = serve::listen(addr).with_context(|| format!("binding {addr}"))?;
    // The address with its port, which is chosen now if the setting says 0.
    tracing::info!(addr = %listener.local_addr()?, "listening");
    Ok(Ready {
        listener,
        config,
        started,
        to_seal,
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
