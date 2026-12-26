//! What a disk does that fails: a block of a table is not what was written there.

use crate::TestDb;

/// Writes over the block that `test.block` names, in the file on the disk, and has Postgres forget what it has of the
/// table in its memory. For a superuser, on a Postgres whose system has `dd`.
const BREAK: &str = "DO $$
DECLARE
    broken REGCLASS := current_setting('test.table')::regclass;
    at BIGINT := current_setting('test.block')::bigint * current_setting('block_size')::bigint + 100;
BEGIN
    CREATE EXTENSION IF NOT EXISTS pg_buffercache;
    CHECKPOINT;
    EXECUTE format('COPY (SELECT repeat(''X'', 64)) TO PROGRAM %L',
        format('dd of=%s/%s bs=1 seek=%s conv=notrunc 2>/dev/null',
               current_setting('data_directory'), pg_relation_filepath(broken), at));
    PERFORM pg_buffercache_evict_relation(broken);
END $$";

impl TestDb {
    /// Breaks a block of a table, counted from 0. Whoever reads it from now on gets an error.
    ///
    /// # Errors
    ///
    /// Fails if Postgres cannot do that, or the table has no such block.
    pub async fn break_block(&self, table: &str, block: u32) -> anyhow::Result<()> {
        let mut conn = self.pool().acquire().await?;
        let blocks: i64 = sqlx::query_scalar(
            "SELECT pg_relation_size($1::regclass) / current_setting('block_size')::bigint
               FROM set_config('test.table', $1, false) AS one, set_config('test.block', $2, false) AS two",
        )
        .bind(table)
        .bind(block.to_string())
        .fetch_one(&mut *conn)
        .await?;
        anyhow::ensure!(
            i64::from(block) < blocks,
            "{table} has only {blocks} blocks"
        );
        sqlx::raw_sql(BREAK).execute(&mut *conn).await?;
        Ok(())
    }
}
