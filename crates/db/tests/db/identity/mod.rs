//! Accounts, sessions, reset links and setting the server up.

mod accounts;
mod admin;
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

/// Gives the tasks time to run into a lock, and makes sure that none of them gets past it.
async fn still_waits<T: 'static>(tasks: &mut JoinSet<T>) {
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(tasks.try_join_next().is_none(), "it did not wait");
}
