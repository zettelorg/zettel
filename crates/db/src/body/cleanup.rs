//! Deleting what no browser needs any more.

use super::Writer;
use super::column::in_time;
use crate::{Db, DbError};

/// How many rows one call deletes of each kind.
const MOST: i64 = 5_000;

impl Db {
    /// Deletes up to 5,000 entries that are older than 7 days and either in the snapshot, or of an older
    /// document that was not kept as damaged. A page that cannot be read keeps all, because its log may be
    /// what is left of it. Then the client ids of older documents without entries. Returns
    /// how many entries there were: at 0 nothing is left to do.
    ///
    /// # Errors
    ///
    /// Fails if a query fails, or `writer` is not the newest.
    pub async fn clean_log(&self, writer: &Writer) -> Result<u64, DbError> {
        in_time(async {
            let mut tx = self.body_pool.begin().await?;
            writer.hold(&mut tx).await?;
            let entries = sqlx::query(
                "WITH old AS (
                   SELECT u.workspace_id, u.page_id, u.generation, u.seq FROM page_doc_update u
                     JOIN page_doc d ON d.workspace_id = u.workspace_id AND d.page_id = u.page_id
                    WHERE u.created_at < now() - interval '7 days'
                      AND ((u.generation = d.generation AND u.seq <= d.snapshot_seq AND d.damage IS NULL)
                        OR (u.generation < d.generation AND NOT EXISTS (
                             SELECT 1 FROM page_doc_damaged x
                              WHERE x.workspace_id = u.workspace_id AND x.page_id = u.page_id
                                AND x.generation = u.generation)))
                    ORDER BY u.created_at LIMIT $1)
                 DELETE FROM page_doc_update u USING old
                  WHERE u.workspace_id = old.workspace_id AND u.page_id = old.page_id
                    AND u.generation = old.generation AND u.seq = old.seq",
            )
            .bind(MOST)
            .execute(&mut *tx)
            .await?;
            // Few pages have started over, and only those are looked at.
            sqlx::query(
                "WITH old AS (
                   SELECT c.workspace_id, c.page_id, c.generation, c.client_id
                     FROM page_doc d
                    CROSS JOIN LATERAL (
                          SELECT * FROM page_doc_client c
                           WHERE c.workspace_id = d.workspace_id AND c.page_id = d.page_id
                             AND c.generation < d.generation
                             AND NOT EXISTS (
                                 SELECT 1 FROM page_doc_update u
                                  WHERE u.workspace_id = c.workspace_id AND u.page_id = c.page_id
                                    AND u.generation = c.generation)) c
                    WHERE d.generation > 1 LIMIT $1)
                 DELETE FROM page_doc_client c USING old
                  WHERE c.workspace_id = old.workspace_id AND c.page_id = old.page_id
                    AND c.generation = old.generation AND c.client_id = old.client_id",
            )
            .bind(MOST)
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
            Ok(entries.rows_affected())
        })
        .await
    }
}
