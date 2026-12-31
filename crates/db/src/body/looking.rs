//! Opening a page writes a little, and must not wait for that.
//!
//! Even a lock on a row is written down, so the `COMMIT` of whoever only reads under one waits for the copies of the
//! database like any other. While those machines are away nobody could open a page.

use sqlx::{PgPool, Postgres, Transaction};

/// Begins a transaction whose `COMMIT` waits for nothing.
///
/// **It is only ever for one that stores nothing which somebody has typed or was told is saved:** locks, the empty
/// document of a page that was never opened, and what this server finds out about a document and would find out again.
/// If that is lost with the machine, it is made anew. What people type is stored by `save.rs`, whose `COMMIT` also waits
/// for everything that was written before it, this included. `tests/db/doors.rs` has a list of who calls this.
pub(super) async fn begin_with_nothing_typed(
    pool: &PgPool,
) -> Result<Transaction<'static, Postgres>, sqlx::Error> {
    pool.begin_with("BEGIN; SET LOCAL synchronous_commit = off")
        .await
}
