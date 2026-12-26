//! Whether a connection is a session of its own.
//!
//! A pooler such as PgBouncer can give each transaction to another session (`pool_mode = transaction`). Then
//! nothing here holds: the lock of the server is given to a session that others use as well, so two servers
//! both have it, and the settings of a connection are gone with the next statement.

use anyhow::ensure;
use sqlx::{Connection as _, PgConnection, Row as _};

use crate::connect::DURABLE;

const POOLER: &str = "DATABASE_URL does not lead to Postgres itself, but to a pooler that gives each \
                      transaction to another session, such as PgBouncer with `pool_mode = transaction`. \
                      Zettel would lose text behind it. Connect to Postgres directly, or set the pooler to \
                      `pool_mode = session`";

/// Fails unless both connections are sessions of their own, and the second one has the settings that were
/// asked for.
///
/// It keeps the session of one busy while it asks the other. A pooler then has to take another session for
/// that, or has given both the same one before. All of it goes without prepared statements, which older poolers
/// do not know.
///
/// # Errors
///
/// Says what is wrong with the address, or that a query failed.
pub(super) async fn require_sessions(
    one: &mut PgConnection,
    other: &mut PgConnection,
) -> anyhow::Result<()> {
    let before = session(one).await?;
    sqlx::raw_sql("SET zettel.session = 'kept'")
        .execute(&mut *one)
        .await?;
    let mut busy = other.begin().await?;
    let others = session(&mut busy).await?;
    let after = session(one).await?;
    let kept = setting(one, "SELECT current_setting('zettel.session', TRUE)").await?;
    busy.rollback().await?;
    let is_its_own = before == after && others != after;
    ensure!(is_its_own && kept.as_deref() == Some("kept"), POOLER);
    let durable = setting(other, "SHOW synchronous_commit").await?;
    let (name, wanted) = DURABLE;
    ensure!(
        durable.as_deref() == Some(wanted),
        "{name} is {durable:?} for this server, although it asks for {wanted:?}: something between it and \
         Postgres leaves out its settings, such as a pooler with `ignore_startup_parameters`. Text that people \
         are told is saved could be lost. Connect to Postgres directly"
    );
    Ok(())
}

async fn session(conn: &mut PgConnection) -> Result<i32, sqlx::Error> {
    let row = sqlx::raw_sql("SELECT pg_backend_pid()");
    row.fetch_one(conn).await?.try_get(0)
}

async fn setting(
    conn: &mut PgConnection,
    ask: &'static str,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::raw_sql(ask).fetch_one(conn).await?.try_get(0)
}

#[cfg(test)]
#[path = "sessions_tests.rs"]
mod tests;
