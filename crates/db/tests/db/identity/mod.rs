//! Accounts, sessions, reset links and setting the server up.

mod accounts;
mod admin;
mod link_makers;
mod open_invites;
mod own_password;
mod reset_links;
mod resets;
pub(crate) mod sessions;
mod setup;
mod workspace_writes;

use std::time::Duration;

use anyhow::Result;
use sqlx::{Postgres, Transaction};
use tokio::task::JoinSet;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::Actor;

/// A password reset of the account that has done everything but commit.
async fn own_reset(db: &TestDb, actor: &Actor) -> Result<Transaction<'static, Postgres>> {
    let mut tx = db.pool().begin().await?;
    for sql in [
        "UPDATE users SET password_hash = 'new' WHERE id = $1",
        "DELETE FROM sessions WHERE user_id = $1",
    ] {
        sqlx::query(sql).bind(actor.id.0).execute(&mut *tx).await?;
    }
    Ok(tx)
}

/// Returns once `count` statements wait for a lock, as Postgres says, and makes sure that none of the
/// tasks has got past it.
pub(crate) async fn still_waits<T: 'static>(
    db: &TestDb,
    tasks: &mut JoinSet<T>,
    count: usize,
) -> Result<()> {
    let waiting = "SELECT pid::text FROM pg_stat_activity
                    WHERE datname = current_database() AND wait_event_type = 'Lock'";
    for _ in 0..600 {
        assert!(tasks.try_join_next().is_none(), "it did not wait");
        if db.texts(waiting, &[]).await?.len() >= count {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    anyhow::bail!("{count} statements should wait for a lock")
}
