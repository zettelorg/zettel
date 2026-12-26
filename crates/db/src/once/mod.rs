//! Every change is made once, however often the request for it arrives.
//!
//! Whoever asks for a change may name it ([`NamedChange`]). The transaction of the change stores that name
//! before anything else, for the account behind the request. So the name is there exactly if the change is,
//! also after a crash. A second request with it waits for the first at the unique key of the table: if that
//! one is committed, nothing happens again, and if it is undone, the second does the work.
//!
//! No writing function has to think of this. `Db::open` is the only way to a transaction, and it asks
//! [`By`] whom.
//!
//! What has no transaction has no name either, and need not: remembering a visit and dropping a question
//! about a connection leave the same behind when they are done twice.

mod answer;
#[cfg(test)]
mod tests;

pub use answer::DoneAlready;

use sha2::{Digest as _, Sha256};
use sqlx::PgConnection;
use zettel_api::{ApiErrorCode, ChangeKey, Made, UserId, WorkspaceId};

use crate::{DbError, InstanceAdmin, Refusal, Scope, SessionPrincipal};

/// How many names are kept for one account, however many it uses in a day. The oldest go first.
pub(crate) const KEPT: i64 = 5000;

/// How many of those that are too many go with each new one. More than one, so that the number falls.
const DROPPED: i64 = 10;

/// A request for a change, with the key that its sender gave it. Only hashes of both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NamedChange {
    key: [u8; 32],
    /// Of what is asked for, together with the key. A password may be in there, and by itself its hash would
    /// let whoever reads the database try out passwords.
    request: [u8; 32],
}

impl NamedChange {
    /// `address` is the path with its query. All three tell one request from another.
    #[must_use]
    pub fn new(key: ChangeKey, method: &str, address: &str, body: &[u8]) -> Self {
        let key = key.0.as_bytes();
        // The key has a fixed length, and no method and no address has a line break in it.
        let request = Sha256::new()
            .chain_update(key)
            .chain_update(method)
            .chain_update("\n")
            .chain_update(address)
            .chain_update("\n")
            .chain_update(body)
            .finalize()
            .into();
        Self {
            key: Sha256::digest(key).into(),
            request,
        }
    }
}

/// In whose name a transaction is opened.
#[derive(Debug, Clone, Copy)]
pub(crate) enum By {
    /// An account that is known, and how it names the change, if it does.
    Account(UserId, Option<NamedChange>),
    /// See [`Unnamed`].
    Nobody,
}

/// Why a transaction has no name to look for.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Unnamed {
    /// Whoever signs in is only known afterwards, and without the answer has no session. The second one signs
    /// in again, and ends nothing but the session that nobody holds.
    SigningIn,
    /// The browser is signed out, once or twice.
    SigningOut,
    /// A link that works once: the first setup, a new password, an account by an invite. The second request
    /// finds it used up.
    Link,
    /// The server itself, somebody at its command line, or the provider.
    Machine,
}

impl From<Unnamed> for By {
    fn from(_why: Unnamed) -> Self {
        Self::Nobody
    }
}

impl From<&SessionPrincipal> for By {
    fn from(person: &SessionPrincipal) -> Self {
        Self::Account(person.user_id(), person.change())
    }
}

impl From<&InstanceAdmin> for By {
    fn from(admin: &InstanceAdmin) -> Self {
        Self::Account(admin.user_id(), admin.change())
    }
}

impl From<&Scope> for By {
    fn from(scope: &Scope) -> Self {
        Self::Account(scope.user_id(), scope.change())
    }
}

/// A name that a transaction has stored, and that goes with it if it is undone.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Claim {
    user: UserId,
    key: [u8; 32],
}

impl Claim {
    /// Stores the name of the change that `by` asks for, if it has one. Waits for another transaction with
    /// the same name.
    ///
    /// Refuses as [`Refusal::DONE_ALREADY`] a change that was made, and as [`Refusal::KEY_USED`] a key that
    /// belongs to another one.
    pub(crate) async fn take(conn: &mut PgConnection, by: By) -> Result<Option<Self>, DbError> {
        let By::Account(user, Some(NamedChange { key, request })) = by else {
            return Ok(None);
        };
        // Those that are too many are read without a lock, because `OFFSET` would lock all before them, and
        // left out if another change of the account is dropping them.
        let new = sqlx::query(
            "WITH old AS MATERIALIZED (
               SELECT key_sha256 AS key FROM done_changes WHERE user_id = $1 ORDER BY at DESC OFFSET $4 LIMIT $5
             ), free AS MATERIALIZED (
               SELECT key_sha256 AS key FROM done_changes
                WHERE user_id = $1 AND key_sha256 IN (SELECT key FROM old)
                  FOR UPDATE SKIP LOCKED
             ), dropped AS (
               DELETE FROM done_changes WHERE user_id = $1 AND key_sha256 IN (SELECT key FROM free)
             )
             INSERT INTO done_changes (user_id, key_sha256, request_sha256) VALUES ($1, $2, $3)
             ON CONFLICT (user_id, key_sha256) DO NOTHING",
        )
        .bind(user.0)
        .bind(key.as_slice())
        .bind(request.as_slice())
        .bind(KEPT - 1)
        .bind(DROPPED)
        .execute(&mut *conn)
        .await?;
        if new.rows_affected() == 1 {
            return Ok(Some(Self { user, key }));
        }
        // By another statement, because the one above does not see what it waited for.
        Err(answer::refusal(conn, user, &key, &request).await?.into())
    }

    /// Adds what the change has made.
    pub(crate) async fn note(
        self,
        conn: &mut PgConnection,
        made: Made,
        workspace: WorkspaceId,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "UPDATE done_changes SET made_kind = $3, made_id = $4, made_in = $5
              WHERE user_id = $1 AND key_sha256 = $2",
        )
        .bind(self.user.0)
        .bind(self.key.as_slice())
        .bind(made.kind())
        .bind(made.id())
        .bind(workspace.0)
        .execute(conn)
        .await
        .map(drop)
    }
}

impl Refusal {
    /// For a change that was made before, by a request with the same key.
    pub const DONE_ALREADY: Self = Self::new(
        ApiErrorCode::AlreadyDone,
        "this was done already, and nothing was changed a second time",
    );

    /// For a key that the account has used for something else.
    pub const KEY_USED: Self = Self::new(
        ApiErrorCode::BadRequest,
        "this `Change-Key` was used for another change: make a new one for each",
    );
}
