//! A provider that gets another name for itself.

use zettel_api::ApiErrorCode;

use crate::once::Unnamed;
use crate::{Db, DbError, Refusal};

const CONNECTED_TO_BOTH: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "somebody is connected under the new address already",
);

impl Db {
    /// Moves every connection from `old` to `new`, and says how many there were. For a provider whose
    /// address changed, which otherwise would know nobody any more. Sessions go on.
    ///
    /// # Errors
    ///
    /// `conflict`, without any change, if one of the people or accounts is connected under `new`
    /// already. Otherwise fails if a query fails.
    pub async fn move_issuer(&self, old: &str, new: &str) -> Result<u64, DbError> {
        if old == new {
            return Ok(0);
        }
        let mut tx = self.write(Unnamed::Machine).await?;
        let clashes: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM identities a JOIN identities b
                                ON b.subject = a.subject OR b.user_id = a.user_id
                             WHERE a.issuer = $1 AND b.issuer = $2)",
        )
        .bind(old)
        .bind(new)
        .fetch_one(tx.conn())
        .await?;
        if clashes {
            return Err(CONNECTED_TO_BOTH.into());
        }
        // `sso_sessions` follows by its foreign key. Attempts under way expire by themselves.
        let moved = sqlx::query("UPDATE identities SET issuer = $2 WHERE issuer = $1")
            .bind(old)
            .bind(new)
            .execute(tx.conn())
            .await?;
        tx.commit().await?;
        Ok(moved.rows_affected())
    }
}
