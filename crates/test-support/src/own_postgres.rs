//! A Postgres for one test that kills it.
//!
//! The one that all tests share does not care about its files, because nothing there has to survive. This one
//! is as somebody runs it who has something to lose.

use std::time::Duration;

use anyhow::Context as _;
use sqlx::postgres::PgConnectOptions;
use sqlx::{Connection as _, PgConnection};
use testcontainers_modules::postgres::Postgres;
use testcontainers_modules::testcontainers::core::IntoContainerPort as _;
use testcontainers_modules::testcontainers::runners::AsyncRunner as _;
use testcontainers_modules::testcontainers::{ContainerAsync, ImageExt as _};
use tokio::process::Command;

use crate::container::{LABEL_KEY, POSTGRES_TAG};
use crate::until::{Seen, until_within};
use crate::{TestDb, build_template};

/// How long it may take to repair itself after it was killed.
const START_LIMIT: Duration = Duration::from_secs(60);

/// It is removed when this is dropped.
#[derive(Debug)]
pub struct OwnPostgres {
    container: ContainerAsync<Postgres>,
    admin: PgConnectOptions,
}

impl OwnPostgres {
    /// Starts it, with the template of [`TestDb`]. `port` has to be one that nobody is given meanwhile: Docker
    /// would choose another one after each start.
    ///
    /// # Errors
    ///
    /// Fails without Docker, or if the port is taken.
    pub async fn start(port: u16) -> anyhow::Result<Self> {
        let container = Postgres::default()
            // The module starts it with `fsync=off` unless it is asked not to.
            .with_fsync_enabled()
            .with_tag(POSTGRES_TAG)
            .with_mapped_port(port, 5432.tcp())
            .with_label(LABEL_KEY, "own-postgres")
            .with_startup_timeout(Duration::from_secs(180))
            .start()
            .await
            .context("starting a Postgres (is Docker running and reachable?)")?;
        let host = container.get_host().await?.to_string();
        let admin = PgConnectOptions::new_without_pgpass()
            .host(&host)
            .port(port)
            .username("postgres")
            .password("postgres")
            .database("postgres");
        cares_about_its_files(&admin).await?;
        build_template(&admin).await?;
        Ok(Self { container, admin })
    }

    /// A new database in it.
    ///
    /// # Errors
    ///
    /// Fails as [`TestDb::new`] does.
    pub async fn database(&self) -> anyhow::Result<TestDb> {
        TestDb::on(&self.admin).await
    }

    /// Ends all of it at once, in the middle of whatever it is doing.
    ///
    /// # Errors
    ///
    /// Fails if it is not running.
    pub async fn kill(&self) -> anyhow::Result<()> {
        docker(&["kill", "--signal", "KILL", self.container.id()]).await
    }

    /// Starts it again, and waits until it has repaired itself.
    ///
    /// # Errors
    ///
    /// Fails if it does not come back.
    pub async fn start_again(&self) -> anyhow::Result<()> {
        docker(&["start", self.container.id()]).await?;
        let pause = Duration::from_millis(50);
        let back = until_within("Postgres is back", START_LIMIT, pause, async || {
            Ok(match PgConnection::connect_with(&self.admin).await {
                Ok(conn) => Seen::Yes(conn),
                Err(error) => Seen::NotYet(error.to_string()),
            })
        });
        let conn = back.await.context("Postgres does not come back")?;
        Ok(conn.close().await?)
    }
}

/// Fails if it may lose what it has said is stored.
async fn cares_about_its_files(admin: &PgConnectOptions) -> anyhow::Result<()> {
    let mut conn = PgConnection::connect_with(admin).await?;
    let settings: Vec<String> = sqlx::query_scalar(
        "SELECT name || '=' || setting FROM pg_settings
          WHERE name IN ('fsync', 'synchronous_commit', 'full_page_writes') AND setting <> 'on'",
    )
    .fetch_all(&mut conn)
    .await?;
    conn.close().await?;
    anyhow::ensure!(settings.is_empty(), "Postgres runs with {settings:?}");
    Ok(())
}

/// Runs `docker` with these arguments.
///
/// # Errors
///
/// Fails with what it said if it could not do that.
pub async fn docker(arguments: &[&str]) -> anyhow::Result<()> {
    let output = Command::new("docker").args(arguments).output().await?;
    let said = String::from_utf8_lossy(&output.stderr);
    anyhow::ensure!(output.status.success(), "{}", said.trim());
    Ok(())
}
