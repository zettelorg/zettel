//! nextest setup script: provides a Postgres with a migrated template database
//! to every test that needs one. Configured in `.config/nextest.toml`.
//!
//! ```text
//! nextest-postgres                         setup mode (what nextest runs)
//! nextest-postgres own-container <pid>     owner mode (spawned by setup mode)
//! ```
//!
//! Setup mode:
//!
//! 1. If `ZETTEL_TEST_DATABASE_URL` is set, use that server. Otherwise spawn this
//!    binary in owner mode, detached, and read the URL it reports.
//! 2. Rebuild the template database there.
//! 3. Append `ZETTEL_TEST_DATABASE_URL=<url>` to the file named by `$NEXTEST_ENV`,
//!    which nextest exports to every test process.
//!
//! Owner mode starts the container, reports `ready <url>` (or `error <msg>`)
//! as one line on stdout, then removes the container once process `<pid>`
//! (the nextest run) has exited. See `zettel_test_support::container`.

use std::fs::OpenOptions;
use std::io::{self, BufRead as _, BufReader, Write as _};
use std::process::{Command, ExitCode, Stdio};
use std::time::Instant;

use anyhow::{Context as _, bail};
use zettel_test_support::ADMIN_URL_ENV;
use zettel_test_support::container::TestPostgres;

/// The argument that selects owner mode.
const OWNER_ARG: &str = "own-container";

/// Which half of the protocol this process runs.
enum Mode {
    Setup,
    Owner { watch_pid: u32 },
}

fn main() -> ExitCode {
    let result = parse_mode().and_then(|mode| match mode {
        Mode::Setup => setup(),
        Mode::Owner { watch_pid } => own_container(watch_pid),
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _ = writeln!(io::stderr(), "nextest-postgres: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn parse_mode() -> anyhow::Result<Mode> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [] => Ok(Mode::Setup),
        [mode, pid] if mode == OWNER_ARG => Ok(Mode::Owner {
            watch_pid: pid.parse().context("owner pid")?,
        }),
        _ => bail!("usage: nextest-postgres [{OWNER_ARG} <pid>]"),
    }
}

fn runtime() -> anyhow::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("building the tokio runtime")
}

fn setup() -> anyhow::Result<()> {
    let started = Instant::now();
    let (url, source) = match std::env::var(ADMIN_URL_ENV) {
        Ok(url) => (url, "external server from ZETTEL_TEST_DATABASE_URL"),
        Err(_) => (spawn_owner()?, "container"),
    };
    let admin = url
        .parse()
        .with_context(|| format!("{ADMIN_URL_ENV} is not a Postgres URL"))?;
    runtime()?.block_on(zettel_test_support::build_template(&admin))?;
    export(&url)?;
    writeln!(
        io::stderr(),
        "nextest-postgres: template `{}` ready on the {source} in {:.1?}",
        zettel_test_support::TEMPLATE_DB,
        started.elapsed()
    )?;
    Ok(())
}

/// Hands the URL to the tests through `$NEXTEST_ENV`. Run by hand (no
/// `$NEXTEST_ENV`), print the variable instead so it can be exported.
fn export(url: &str) -> anyhow::Result<()> {
    let line = format!("{ADMIN_URL_ENV}={url}\n");
    match std::env::var_os("NEXTEST_ENV") {
        Some(path) => OpenOptions::new()
            .append(true)
            .create(true)
            .open(&path)
            .and_then(|mut file| file.write_all(line.as_bytes()))
            .with_context(|| format!("writing {}", path.to_string_lossy())),
        None => Ok(io::stdout().write_all(line.as_bytes())?),
    }
}

/// Spawns the owner and returns the admin URL it reports.
///
/// The PID the owner watches is our parent's. `cargo run` replaces itself with
/// the binary (exec) on Unix, so that parent is `cargo-nextest` itself.
fn spawn_owner() -> anyhow::Result<String> {
    let watch_pid = parent_pid();
    let exe = std::env::current_exe().context("locating this binary")?;
    let mut command = Command::new(exe);
    command
        .args([OWNER_ARG, &watch_pid.to_string()])
        // Detached stdio: nextest flags a setup script as leaky while any
        // child still holds its stdout/stderr, and waits on them.
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    detach(&mut command);
    let mut child = command.spawn().context("spawning the container owner")?;
    let stdout = child.stdout.take().context("owner stdout")?;

    let mut line = String::new();
    BufReader::new(stdout).read_line(&mut line)?;
    // Not waited on: the owner keeps running after we exit, by design.
    drop(child);
    match line.trim_end().split_once(' ') {
        Some(("ready", url)) => Ok(url.to_owned()),
        Some(("error", message)) => bail!("{message}"),
        Some(_) | None => bail!("the container owner exited without reporting a URL"),
    }
}

/// A new process group: terminal Ctrl-C (sent to nextest's group) and any
/// group-wide kill by nextest do not reach the owner, which instead notices
/// nextest exit and cleans up.
#[cfg(unix)]
fn detach(command: &mut Command) {
    use std::os::unix::process::CommandExt as _;
    command.process_group(0);
}

#[cfg(not(unix))]
fn detach(_command: &mut Command) {}

#[cfg(unix)]
fn parent_pid() -> u32 {
    std::os::unix::process::parent_id()
}

#[cfg(not(unix))]
fn parent_pid() -> u32 {
    // No parent-PID API outside Unix: watch ourselves, which keeps the
    // container only as long as the setup script. Unix is the supported path.
    std::process::id()
}

/// Owner mode: start, report, wait for the run to end, remove.
fn own_container(watch_pid: u32) -> anyhow::Result<()> {
    runtime()?.block_on(async {
        let postgres = match TestPostgres::start(watch_pid).await {
            Ok(postgres) => postgres,
            Err(error) => {
                report(&format!("error {error:#}"))?;
                return Err(error);
            }
        };
        if let Err(error) = report(&format!("ready {}", postgres.admin_url())) {
            // Setup mode is gone; nobody will use the container.
            postgres.remove().await?;
            return Err(error);
        }
        postgres.remove_after_exit_of(watch_pid).await
    })
}

/// Writes the one-line status to the setup process.
fn report(line: &str) -> anyhow::Result<()> {
    let mut stdout = io::stdout().lock();
    // A newline inside an error message would cut the protocol line short.
    writeln!(stdout, "{}", line.replace('\n', " "))?;
    stdout.flush()?;
    Ok(())
}
