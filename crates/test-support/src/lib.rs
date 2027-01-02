//! Postgres for tests: one container per `cargo nextest run`, one migrated
//! template database, and a fresh clone of it for every test.
//!
//! How the pieces fit:
//!
//! 1. Before any test that needs a database, nextest runs the setup script
//!    `nextest-postgres` (`src/bin/nextest_postgres.rs`, wired up in
//!    `.config/nextest.toml`). It starts Postgres (see [`container`] for how
//!    the container outlives the script and is removed afterwards), builds
//!    [`TEMPLATE_DB`] with [`build_template`], and exports
//!    [`ADMIN_URL_ENV`] to every test process through `$NEXTEST_ENV`.
//! 2. Each test calls [`TestDb::new`], which runs
//!    `CREATE DATABASE test_<unique> TEMPLATE zettel_template` (a file-level
//!    copy: milliseconds, no migrations replayed) and hands back a pool for
//!    it. [`TestDb::close`] drops the database again.
//!
//! If [`ADMIN_URL_ENV`] is already set when the setup script starts (an
//! external Postgres, e.g. a CI service container), no container is started;
//! only the template is rebuilt.

mod broken_disk;
mod browser;
pub mod container;
mod cookies;
mod db_name;
mod door;
pub mod fixtures;
mod lost;
pub mod notion;
pub mod open_page;
mod own_postgres;
pub mod page_client;
mod plans;
mod proxy;
#[cfg(unix)]
pub mod shell;
pub mod socket;
mod template;
mod test_db;
pub mod trilium;
mod until;
pub mod vault;

pub use browser::{Browser, lines};
pub use cookies::Cookies;
pub use db_name::DbName;
pub use lost::Stored;
pub use own_postgres::{OwnPostgres, docker};
pub use page_client::PageClient;
pub use plans::looked_at;
pub use proxy::Proxy;
pub use template::{MIGRATOR, TEMPLATE_DB, build_template, migrations};
pub use test_db::{Original, TestDb, unreachable_pool};
pub use until::{
    AS_LONG_AS_IT_TAKES, Seen, passes, patience, until, until_equal, until_found, until_seen,
    until_some, until_within, wait_until,
};

/// Environment variable holding the admin connection URL (a superuser, or a
/// role with `CREATEDB`, connected to a maintenance database such as
/// `postgres`). Set by the setup script, or by you for an external server.
pub const ADMIN_URL_ENV: &str = "ZETTEL_TEST_DATABASE_URL";
