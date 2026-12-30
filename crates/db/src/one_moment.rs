//! Reading several things that have to fit together.

use sqlx::{Postgres, Transaction};

use crate::{Db, DbError};

impl Db {
    /// A transaction that only reads, and that sees everything as it is at its first statement, whatever others write
    /// meanwhile. End it with a `commit`: one that is dropped keeps its connection for a moment longer.
    pub(crate) async fn one_moment(&self) -> Result<Transaction<'static, Postgres>, DbError> {
        let begin = "BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY";
        Ok(self.pool.begin_with(begin).await?)
    }
}
