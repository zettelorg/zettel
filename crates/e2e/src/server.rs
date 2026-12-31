//! `zettel` as a process.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::{ExitStatus, Stdio};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use rustix::process::{Pid, Signal, kill_process};
use tempfile::TempDir;
use tokio::process::{Child, Command};
use zettel_api::SetupToken;
use zettel_test_support::patience;
use zettel_test_support::shell::Ran;

use crate::output::Output;
use crate::port::free_address;
use crate::programs::program;

/// Docker kills a container that has not stopped after this long.
const STOP_LIMIT: Duration = Duration::from_secs(10);

/// What `zettel` finds in its environment, and nothing else.
#[derive(Debug, Clone)]
pub struct Settings {
    address: SocketAddr,
    variables: BTreeMap<String, OsString>,
    /// Of this server and of those that take its place.
    home: Arc<TempDir>,
    /// The system kills the server when it takes more than so many MiB.
    limit: Option<usize>,
}

impl Settings {
    /// The least that a server needs: a database, and an address of its own that people reach it at.
    ///
    /// # Errors
    ///
    /// Fails without a free port.
    pub fn new(database_url: &str) -> Result<Self> {
        let address = free_address()?;
        let settings = Self {
            address,
            variables: BTreeMap::new(),
            home: Arc::new(TempDir::new()?),
            limit: None,
        };
        let cache = settings.cache();
        Ok(settings
            .set("DATABASE_URL", database_url)
            .set("ZETTEL_BIND", address.to_string())
            .set("ZETTEL_PUBLIC_URL", format!("http://{address}"))
            .set("ZETTEL_CACHE_DIR", cache))
    }

    #[must_use]
    pub fn set(mut self, name: &str, value: impl Into<OsString>) -> Self {
        self.variables.insert(name.to_owned(), value.into());
        self
    }

    #[must_use]
    pub fn unset(mut self, name: &str) -> Self {
        self.variables.remove(name);
        self
    }

    /// Where the server keeps its search indexes. It goes with the last of these settings.
    #[must_use]
    pub fn cache(&self) -> PathBuf {
        self.home.path().join("cache")
    }

    /// Puts the server into a group of its own that may take so many MiB, as a container does. It needs systemd, so
    /// nothing that runs everywhere can use it.
    #[must_use]
    pub fn limit_to(mut self, mib: usize) -> Self {
        self.limit = Some(mib);
        self
    }

    /// Where the server listens.
    #[must_use]
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    fn command(&self) -> Result<Command> {
        let zettel = program("zettel")?;
        let mut command = if let Some(mib) = self.limit {
            // It becomes the server, under the same process id.
            let mut command = Command::new("systemd-run");
            let scope = [
                "--user",
                "--scope",
                "--quiet",
                "-p",
                "MemorySwapMax=0",
                "-p",
            ];
            command.args(scope).arg(format!("MemoryMax={mib}M"));
            command.arg("--").arg(zettel);
            command
        } else {
            Command::new(zettel)
        };
        command.env_clear();
        if self.limit.is_some() {
            // Where systemd is.
            let session = ["XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"];
            let found = session.map(|name| Some((name, std::env::var_os(name)?)));
            command.envs(found.into_iter().flatten());
        }
        command
            .envs(&self.variables)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        Ok(command)
    }

    /// Runs `zettel` with these arguments. It has to end by itself.
    ///
    /// # Errors
    ///
    /// Fails if it does not, or is killed.
    pub async fn run(&self, arguments: &[&str]) -> Result<Ran> {
        let mut command = self.command()?;
        let ended = tokio::time::timeout(patience(), command.args(arguments).output()).await;
        let output = ended.context("it did not end")??;
        Ok(Ran {
            code: output.status.code().context("it was killed")?,
            out: String::from_utf8(output.stdout)?,
            err: String::from_utf8(output.stderr)?,
        })
    }

    /// Starts a server, which need not be ready.
    ///
    /// # Errors
    ///
    /// Fails if there is no such program.
    pub fn spawn(&self) -> Result<Server> {
        self.begin(&[])
    }

    /// Starts `zettel` with these arguments and does not wait for its end: for a command that waits for
    /// something, whose log is read meanwhile.
    ///
    /// # Errors
    ///
    /// Fails if there is no such program.
    pub fn begin(&self, arguments: &[&str]) -> Result<Server> {
        let mut child = self.command()?.args(arguments).spawn()?;
        Ok(Server {
            output: Output::of(&mut child)?,
            child,
            settings: self.clone(),
            is_expected_to_end: false,
        })
    }

    /// Starts a server and waits until it says that it listens.
    ///
    /// # Errors
    ///
    /// Fails with its log if it ends instead.
    pub async fn start(&self) -> Result<Server> {
        let server = self.spawn()?;
        let address = server.output.line(|line| {
            let (_, address) = line.split_once("listening addr=")?;
            address.trim().parse::<SocketAddr>().ok()
        });
        let address = address.await?;
        ensure!(address.port() == self.address.port(), "it is at {address}");
        Ok(server)
    }
}

/// A running server. When this is dropped it is killed. It also shows its log then, unless it had ended as
/// the test wanted it to.
#[derive(Debug)]
pub struct Server {
    child: Child,
    output: Output,
    settings: Settings,
    is_expected_to_end: bool,
}

impl Server {
    #[must_use]
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// How people reach it.
    #[must_use]
    pub fn url(&self) -> String {
        format!("http://{}", self.settings.address)
    }

    #[must_use]
    pub fn log(&self) -> String {
        self.output.all()
    }

    /// Waits for a line with `text` in the log.
    ///
    /// # Errors
    ///
    /// Fails if there never is one.
    pub async fn says(&self, text: &str) -> Result<()> {
        let line = self.output.line(|line| line.contains(text).then_some(()));
        line.await.with_context(|| format!("waiting for {text:?}"))
    }

    /// What comes after `before` in a line that begins with it.
    ///
    /// # Errors
    ///
    /// Fails if there is no such line.
    pub async fn line_after(&self, before: &str) -> Result<String> {
        let line = self
            .output
            .line(|line| Some(line.strip_prefix(before)?.to_owned()));
        line.await
            .with_context(|| format!("waiting for {before:?}"))
    }

    /// The secret in the link that a new server prints for its first visitor.
    ///
    /// # Errors
    ///
    /// Fails if it prints none.
    pub async fn setup_token(&self) -> Result<SetupToken> {
        let link = format!("Set up Zettel: {}/setup#", self.url());
        Ok(self.line_after(&link).await?.try_into()?)
    }

    /// The process, as the system knows it.
    ///
    /// # Errors
    ///
    /// Fails if it has ended.
    pub fn id(&self) -> Result<u32> {
        self.child.id().context("it has ended")
    }

    /// Lets go of both of its outputs: from now on nobody reads what it writes, and each line fails.
    pub async fn stop_reading(&mut self) {
        self.output.stop_reading().await;
    }

    /// Asks it to stop, as `docker stop` does.
    ///
    /// # Errors
    ///
    /// Fails if it has ended.
    pub fn terminate(&mut self) -> Result<()> {
        let id = Pid::from_raw(self.id()?.try_into()?).context("no process")?;
        Ok(kill_process(id, Signal::TERM)?)
    }

    /// Waits for its end after [`Server::terminate`].
    ///
    /// # Errors
    ///
    /// Fails if that takes longer than Docker waits.
    pub async fn ends(&mut self) -> Result<ExitStatus> {
        let ended = tokio::time::timeout(STOP_LIMIT, self.child.wait()).await;
        let ended = ended.context("it did not stop")??;
        self.is_expected_to_end = ended.success();
        Ok(ended)
    }

    /// Stops it, and expects that it does so cleanly and in time.
    ///
    /// # Errors
    ///
    /// Fails if it does not.
    pub async fn stop(mut self) -> Result<()> {
        self.terminate()?;
        let ended = self.ends().await?;
        ensure!(ended.success(), "it ended with {ended}");
        Ok(())
    }

    /// Kills it in the middle of whatever it is doing, and waits until it is gone.
    ///
    /// # Errors
    ///
    /// Fails if it had ended before.
    pub async fn kill(&mut self) -> Result<()> {
        let ended = self.child.try_wait()?;
        ensure!(ended.is_none(), "it had ended by itself");
        self.child.kill().await?;
        self.is_expected_to_end = true;
        Ok(())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if !self.is_expected_to_end {
            self.output.show("zettel");
        }
    }
}
