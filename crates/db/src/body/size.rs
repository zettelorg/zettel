//! How large a body is, for whoever wants to know before reading it.

use super::BodyRef;
use crate::codec::decode;
use crate::steps::statement;
use crate::{Db, DbError};

impl Db {
    /// The bytes that [`Db::read_body`] would read: the snapshot, and the log after it. 0 for a page that was never
    /// opened or is gone. They are not read for this.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn body_bytes(&self, body: &BodyRef) -> Result<usize, DbError> {
        let bytes = sqlx::query_scalar(
            "SELECT coalesce(octet_length(d.snapshot), 0) + coalesce((
                       SELECT sum(octet_length(u.data)) FROM page_doc_update u
                        WHERE u.workspace_id = d.workspace_id AND u.page_id = d.page_id
                          AND u.generation = d.generation AND u.seq > d.snapshot_seq), 0)
               FROM page_doc d WHERE d.workspace_id = $1 AND d.page_id = $2",
        )
        .bind(body.workspace.0)
        .bind(body.page.0);
        let bytes: Option<i64> = statement(bytes.fetch_optional(&self.pool)).await?;
        decode(bytes.unwrap_or(0))
    }
}
