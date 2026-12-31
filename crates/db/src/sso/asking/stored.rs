//! Every refresh token that is stored, for a server that seals them with another key: also those that wait for somebody to
//! say yes, or for the desktop app to come for its session.

use uuid::Uuid;

use super::SealedRefreshToken;
use crate::steps::statement;
use crate::{Db, DbError};

/// Where tokens are. **A token goes from each to one further down and never back**: the app comes for its session and gets it, or
/// a question, and a yes makes a connection. So whoever looks through them in this order meets each. Whoever takes one along
/// deletes its row and goes on with the bytes that this gives back: whoever wants to seal the row again waits for that, and then
/// finds none, or it was sealed before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Table {
    AppSignIns,
    PendingLinks,
    Connections,
}

/// The way through all of them.
#[derive(Debug, Clone)]
pub struct TokenWalk {
    table: Option<Table>,
    after: (String, String),
}

impl Default for TokenWalk {
    fn default() -> Self {
        Self::at(Some(Table::AppSignIns))
    }
}

impl TokenWalk {
    /// The beginning of this table.
    fn at(table: Option<Table>) -> Self {
        let first = match table {
            Some(Table::AppSignIns | Table::PendingLinks) => Uuid::nil().to_string(),
            Some(Table::Connections) | None => String::new(),
        };
        let after = (first, String::new());
        Self { table, after }
    }
}

/// One of them, with all that it takes to open it and to store another one in its place.
#[derive(Clone)]
pub struct StoredToken {
    table: Table,
    row: (String, String),
    subject: String,
    token: SealedRefreshToken,
}

impl StoredToken {
    /// The provider's name for the person that it is about.
    #[must_use]
    pub fn subject(&self) -> &str {
        &self.subject
    }

    #[must_use]
    pub fn token(&self) -> &SealedRefreshToken {
        &self.token
    }
}

impl std::fmt::Debug for StoredToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredToken")
            .field("table", &self.table)
            .finish_non_exhaustive()
    }
}

impl Db {
    /// The next tokens on this way, up to `limit` of them, or none at the end of one of the tables. `None` at the end of the
    /// way.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn stored_refresh_tokens(
        &self,
        walk: &mut TokenWalk,
        limit: u32,
    ) -> Result<Option<Vec<StoredToken>>, DbError> {
        let Some(table) = walk.table else {
            return Ok(None);
        };
        let (sql, next) = match table {
            Table::PendingLinks => (
                "SELECT id::text, '', subject, refresh_sealed FROM sso_pending_links
                  WHERE refresh_sealed IS NOT NULL AND id > $1::uuid AND $2::text = '' ORDER BY id LIMIT $3",
                Some(Table::Connections),
            ),
            Table::AppSignIns => (
                "SELECT id::text, '', subject, refresh_sealed FROM sso_app_sign_ins
                  WHERE refresh_sealed IS NOT NULL AND id > $1::uuid AND $2::text = '' ORDER BY id LIMIT $3",
                Some(Table::PendingLinks),
            ),
            Table::Connections => (
                "SELECT issuer, subject, subject, sealed FROM sso_refresh_tokens
                  WHERE (issuer, subject) > ($1, $2) ORDER BY issuer, subject LIMIT $3",
                None,
            ),
        };
        let asked = sqlx::query_as(sql)
            .bind(&walk.after.0)
            .bind(&walk.after.1)
            .bind(i64::from(limit));
        let rows: Vec<(String, String, String, Vec<u8>)> =
            statement(asked.fetch_all(&self.pool)).await?;
        match rows.last() {
            Some((first, second, ..)) => walk.after = (first.clone(), second.clone()),
            None => *walk = TokenWalk::at(next),
        }
        let tokens = rows.into_iter().map(|(first, second, subject, sealed)| {
            let (row, token) = ((first, second), SealedRefreshToken(sealed));
            StoredToken {
                table,
                row,
                subject,
                token,
            }
        });
        Ok(Some(tokens.collect()))
    }

    /// Stores the same token once more, sealed with another key, where `was` still is. Says whether it was there: somebody may
    /// have signed in meanwhile, or the provider has given another one.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn store_token_again(
        &self,
        was: &StoredToken,
        now: &SealedRefreshToken,
    ) -> Result<bool, DbError> {
        let sql = match was.table {
            Table::PendingLinks => {
                "UPDATE sso_pending_links SET refresh_sealed = $4
                  WHERE id = $1::uuid AND $2::text = '' AND refresh_sealed = $3"
            }
            Table::AppSignIns => {
                "UPDATE sso_app_sign_ins SET refresh_sealed = $4
                  WHERE id = $1::uuid AND $2::text = '' AND refresh_sealed = $3"
            }
            Table::Connections => {
                "UPDATE sso_refresh_tokens SET sealed = $4, closed_at = NULL WHERE issuer = $1 AND subject = $2 AND sealed = $3"
            }
        };
        let stored = sqlx::query(sql)
            .bind(&was.row.0)
            .bind(&was.row.1)
            .bind(was.token.as_bytes())
            .bind(now.as_bytes());
        let stored = statement(stored.execute(&self.pool)).await?;
        Ok(stored.rows_affected() == 1)
    }
}
