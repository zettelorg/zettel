//! The per-run Postgres container, and how it outlives the setup script.
//!
//! # Lifetime
//!
//! nextest has setup scripts but no teardown scripts, and the setup script
//! exits before the first test starts. Whatever owns the container must
//! therefore be something other than the script, and must notice when the
//! test run is over. The options considered:
//!
//! - **testcontainers' default** (remove on `Drop`): the container would die
//!   with the setup script, before any test ran.
//! - **Reusable containers** (`reusable-containers` feature, a stable name):
//!   the container survives, but nothing ever removes it. It leaks by design
//!   and outlives the migrations it was built for.
//! - **A Ryuk reaper** (what the Java/Go testcontainers do): removes labelled
//!   containers some seconds after the last client disconnects. testcontainers-rs
//!   does not ship it, and wiring it up ourselves needs the Docker socket path
//!   mounted into another container (which varies across Docker Desktop,
//!   rootless Docker and Podman) plus a connection kept alive across processes.
//! - **An owner process tied to the nextest process** (chosen). The setup
//!   script re-executes itself as a detached *owner*: a new process group with
//!   stdio detached, so nextest neither waits for it nor reports it as leaked,
//!   and Ctrl-C in the terminal does not reach it. The owner starts the
//!   container, reports its URL on a pipe, then polls the PID of the
//!   `cargo-nextest` process that ran the script. When that process is gone
//!   (the run finished, failed, was interrupted or was killed), the owner
//!   removes the container and exits.
//!
//! Residual risk: if the owner itself is SIGKILLed or the machine dies, the
//! container survives. It carries the label [`LABEL_KEY`]`=`[`LABEL_VALUE`],
//! so `docker rm -f $(docker ps -aq --filter label=zettel.test-support=nextest-postgres)`
//! cleans up. SIGTERM/SIGINT sent to the owner directly are handled by
//! testcontainers' `watchdog`, which removes the container before exiting.

use std::path::Path;
use std::time::Duration;

use anyhow::Context as _;

use crate::until::{Seen, until_within};
use testcontainers_modules::postgres::Postgres;
use testcontainers_modules::testcontainers::runners::AsyncRunner as _;
use testcontainers_modules::testcontainers::{ContainerAsync, ImageExt as _};

/// The Postgres image tag. Keep it on the major version production runs.
pub const POSTGRES_TAG: &str = "18-alpine";

/// Label on every container this crate starts, for manual cleanup.
pub const LABEL_KEY: &str = "zettel.test-support";
/// Value of [`LABEL_KEY`].
pub const LABEL_VALUE: &str = "nextest-postgres";

/// How often the owner checks whether the nextest process is still alive.
const POLL_INTERVAL: Duration = Duration::from_millis(500);

/// Backstop: remove the container after this long even if the watched
/// process somehow still looks alive (e.g. its PID was reused).
const MAX_LIFETIME: Duration = Duration::from_secs(6 * 60 * 60);

/// A running test Postgres.
#[derive(Debug)]
pub struct TestPostgres {
    container: ContainerAsync<Postgres>,
    admin_url: String,
}

impl TestPostgres {
    /// Starts the container and waits until it accepts connections.
    ///
    /// Durability is switched off (`fsync`, `synchronous_commit`,
    /// `full_page_writes`): nothing here needs to survive a crash, and
    /// `CREATE DATABASE` per test is much faster without it. `max_connections`
    /// is raised for the parallel test pools. A password is hashed once and
    /// not 4,096 times: a build without optimizations took 50 ms of the
    /// processor for each connection, and a test opens a dozen.
    ///
    /// Postgres does not clear away and count by itself (`autovacuum`): it would
    /// whenever it has a moment, and a test that looks at a plan, or at how much
    /// a statement reads, would depend on that. While it works on a table it
    /// also sees every row that was there before, so an index leads everybody
    /// past the ones that are gone. A test that needs counts says `ANALYZE`.
    ///
    /// # Errors
    ///
    /// Fails if Docker is unreachable or the container does not become ready.
    pub async fn start(owner_pid: u32) -> anyhow::Result<Self> {
        let container = Postgres::default()
            .with_tag(POSTGRES_TAG)
            .with_cmd([
                "-c",
                "fsync=off",
                "-c",
                "synchronous_commit=off",
                "-c",
                "full_page_writes=off",
                "-c",
                "max_connections=300",
                "-c",
                "autovacuum=off",
            ])
            .with_env_var("POSTGRES_INITDB_ARGS", "-c scram_iterations=1")
            .with_label(LABEL_KEY, LABEL_VALUE)
            .with_label(format!("{LABEL_KEY}.owner-pid"), owner_pid.to_string())
            // Includes pulling the image on a cold machine.
            .with_startup_timeout(Duration::from_secs(180))
            .start()
            .await
            .context("starting the Postgres container (is Docker running and reachable?)")?;
        let host = container.get_host().await?;
        let port = container.get_host_port_ipv4(5432).await?;
        let admin_url = format!("postgres://postgres:postgres@{host}:{port}/postgres");
        Ok(Self {
            container,
            admin_url,
        })
    }

    /// Connection URL for the `postgres` superuser on the maintenance database.
    #[must_use]
    pub fn admin_url(&self) -> &str {
        &self.admin_url
    }

    /// Blocks until `pid` has exited (or six hours pass, in case the PID
    /// was reused), then removes the container.
    ///
    /// # Errors
    ///
    /// Fails if Docker refuses to remove the container.
    pub async fn remove_after_exit_of(self, pid: u32) -> anyhow::Result<()> {
        let gone = until_within(
            "the process has ended",
            MAX_LIFETIME,
            POLL_INTERVAL,
            async || {
                Ok(if is_alive(pid) {
                    Seen::NotYet("it runs".to_owned())
                } else {
                    Seen::Yes(())
                })
            },
        );
        // After that time the number is somebody else's, and the container goes all the same.
        let _: Option<()> = gone.await.ok();
        self.remove().await
    }

    /// Removes the container now.
    ///
    /// # Errors
    ///
    /// Fails if Docker refuses to remove the container.
    pub async fn remove(self) -> anyhow::Result<()> {
        self.container
            .rm()
            .await
            .context("removing the Postgres container")
    }
}

/// Whether process `pid` still exists and is not a zombie.
///
/// Linux: `/proc/<pid>/stat`. Elsewhere: `kill -0`, which every POSIX system
/// ships. (A zombie counts as alive there, but its parent, the shell or mise,
/// reaps it immediately.)
#[must_use]
pub fn is_alive(pid: u32) -> bool {
    if Path::new("/proc/self/stat").exists() {
        return std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .is_ok_and(|stat| !is_zombie_stat(&stat));
    }
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// `/proc/<pid>/stat` is `pid (comm) STATE ...`; `comm` may contain spaces and
/// parentheses, so the state is the first field after the *last* `)`.
fn is_zombie_stat(stat: &str) -> bool {
    stat.rsplit_once(')')
        .and_then(|(_, rest)| rest.split_whitespace().next())
        .is_some_and(|state| state == "Z" || state == "X")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_process_is_alive() {
        assert!(is_alive(std::process::id()));
    }

    #[test]
    fn zombie_state_is_read_after_the_last_paren() {
        assert!(is_zombie_stat("42 (a) b) Z 1 2 3"));
        assert!(!is_zombie_stat("42 (cargo-nextest) S 1 2 3"));
        assert!(!is_zombie_stat("garbage"));
    }
}
