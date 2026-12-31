//! Every change is made once, however often the request for it arrives.
//!
//! Whoever asks for a change may name it ([`NamedChange`]). The transaction of the change stores that name
//! before anything else, for the account behind the request. So the name is there exactly if the change is,
//! also after a crash. A second request with it waits for the first at the unique key of the table: if that
//! one is committed, nothing happens again, and if it is undone, the second does the work.
//!
//! No writing function has to think of this. `Open::begin` is the only way to a transaction, and it asks
//! [`By`] whom. `tests/db/doors.rs` reads the sources to keep it the only one.
//!
//! A second request may never get as far as that: the first one has used up the link that it came with, or
//! ended the session. So whatever is refused is looked up once more ([`crate::Db::done_already`]).
//!
//! A transaction that comes before the change, to take room for a file, must not store the name: what comes after
//! it can fail. It is opened with `Scope::beforehand`. If it makes something that stays when the change is refused, such
//! as a file that the change was to show, it stores a name of its own, which is made of that of the change
//! ([`NamedChange::step`]). So a second request finds what the first one has made, and makes only what is missing.
//!
//! The text of a page is changed by its room, and stored a moment later together with what other people type. The
//! name goes there with the edit (`edits.rs`), and is stored in that transaction.
//!
//! What has no transaction has no name either, and need not: remembering a visit and dropping a question
//! about a connection leave the same behind when they are done twice.

mod answer;
mod edits;
#[cfg(test)]
mod tests;

pub use answer::DoneAlready;
pub(crate) use edits::store_receipts;

use sha2::{Digest as _, Sha256};
use sqlx::PgConnection;
use zettel_api::{ApiErrorCode, CHANGE_KEY, ChangeKey, Made, UserId, WorkspaceId};

use crate::error::is_locked;
use crate::signal::{AskedBy, Author};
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

/// The same while the request is still coming in. A large one need not be kept for this.
#[derive(Debug, Clone)]
pub struct NameOfChange {
    key: ChangeKey,
    request: Sha256,
}

/// What is kept of a key.
fn hash_of(key: ChangeKey) -> [u8; 32] {
    Sha256::digest(key.0.as_bytes()).into()
}

impl NameOfChange {
    /// `address` is the path with its query. Together with the body they tell one request from another.
    #[must_use]
    pub fn begin(key: ChangeKey, method: &str, address: &str) -> Self {
        // The key has a fixed length, and no method and no address has a line break in it.
        let request = Sha256::new()
            .chain_update(key.0.as_bytes())
            .chain_update(method)
            .chain_update("\n")
            .chain_update(address)
            .chain_update("\n");
        Self { key, request }
    }

    /// The next piece of the body.
    pub fn add(&mut self, piece: &[u8]) {
        self.request.update(piece);
    }

    #[must_use]
    pub fn end(self) -> NamedChange {
        NamedChange {
            key: hash_of(self.key),
            request: self.request.finalize().into(),
        }
    }
}

impl NamedChange {
    /// Of a request that is there as a whole.
    #[must_use]
    pub fn new(key: ChangeKey, method: &str, address: &str, body: &[u8]) -> Self {
        let mut name = NameOfChange::begin(key, method, address);
        name.add(body);
        name.end()
    }

    pub(crate) fn has_key(self, key: ChangeKey) -> bool {
        self.key == hash_of(key)
    }

    /// For a change that its sender has not named, and that has to be found again all the same.
    #[must_use]
    pub fn generate() -> Self {
        Self::new(ChangeKey::generate(), "", "", &[])
    }

    /// The name of a step before this change that stays by itself. It is there for the same request and no other.
    #[must_use]
    pub fn step(self, StepNumber(number): StepNumber) -> StepName {
        // The key of a change is the hash of 16 bytes, so none is the hash of this.
        let key = Sha256::new()
            .chain_update("a step before ")
            .chain_update([number])
            .chain_update(self.key);
        StepName(Self {
            key: key.finalize().into(),
            request: self.request,
        })
    }
}

/// What a step before a change goes by. Only [`NamedChange::step`] makes one, so nothing that has it says that the change
/// itself was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepName(NamedChange);

impl StepName {
    /// For the transaction that makes the step.
    pub(crate) fn as_change(self) -> NamedChange {
        self.0
    }
}

/// Which of the steps before a change it is, in the order in which the request asks for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StepNumber(pub u8);

/// In whose name a transaction is opened.
#[derive(Debug, Clone, Copy)]
pub(crate) enum By {
    /// An account that is known, and how it names the change, if it does.
    Account(Author, Option<NamedChange>),
    /// Whoever holds a link: the transaction finds out, or makes the account, and then has to say so with
    /// `Open::is_by`. It cannot be committed before.
    Holder(Option<NamedChange>),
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
    /// What rules of the provider gave goes, one workspace after another, before the connection does. That comes last
    /// and has the name. A second one finds the name first, and one after a crash goes on.
    Disconnecting,
    /// The server itself, somebody at its command line, or the provider.
    Machine,
}

impl By {
    /// How the change is named, if it is.
    pub(crate) fn change(self) -> Option<NamedChange> {
        match self {
            Self::Account(_, change) | Self::Holder(change) => change,
            Self::Nobody => None,
        }
    }

    pub(crate) fn asked_by(&self) -> AskedBy {
        match self {
            Self::Account(author, _) => AskedBy::Somebody(*author),
            Self::Holder(_) | Self::Nobody => AskedBy::Nobody,
        }
    }
}

impl From<Unnamed> for By {
    fn from(_why: Unnamed) -> Self {
        Self::Nobody
    }
}

impl From<&SessionPrincipal> for By {
    fn from(person: &SessionPrincipal) -> Self {
        Self::Account(Author::at_browser(person.user_id()), person.change())
    }
}

impl From<&InstanceAdmin> for By {
    fn from(admin: &InstanceAdmin) -> Self {
        Self::Account(Author::at_browser(admin.user_id()), admin.change())
    }
}

impl From<&Scope> for By {
    fn from(scope: &Scope) -> Self {
        Self::Account(scope.author(), scope.change())
    }
}

/// What a transaction has done about the name of its change.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Naming {
    Claimed(Claim),
    /// See [`By::Holder`].
    Awaited(Option<NamedChange>),
    None,
}

impl Naming {
    /// See [`Claim::take`].
    pub(crate) async fn begin(conn: &mut PgConnection, by: By) -> Result<Self, DbError> {
        match by {
            By::Account(author, Some(change)) => {
                let claim = Claim::take(conn, author.account, change).await?;
                Ok(Self::Claimed(claim))
            }
            By::Holder(change) => Ok(Self::Awaited(change)),
            By::Account(_, None) | By::Nobody => Ok(Self::None),
        }
    }

    /// Now it is known that the change is by `user`.
    pub(crate) async fn is_by(
        &mut self,
        conn: &mut PgConnection,
        user: UserId,
    ) -> Result<(), DbError> {
        if let Self::Awaited(change) = *self {
            let by = By::Account(Author::at_browser(user), change);
            *self = Self::begin(conn, by).await?;
        }
        Ok(())
    }
}

/// A name that a transaction has stored, and that goes with it if it is undone.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Claim {
    user: UserId,
    key: [u8; 32],
}

impl Claim {
    /// Stores the name of the change that `user` asks for. Waits for another transaction with the same name.
    ///
    /// Refuses as [`Refusal::DONE_ALREADY`] a change that was made, and as [`Refusal::KEY_USED`] a key that
    /// belongs to another one. If the other transaction is not over in time, nobody knows whether the change is made: it
    /// may be in its `COMMIT`, which can take long. That is not a failure after which nothing was stored.
    async fn take(
        conn: &mut PgConnection,
        user: UserId,
        NamedChange { key, request }: NamedChange,
    ) -> Result<Self, DbError> {
        // The name itself is not among those that are too many: it would be dropped here, not be found
        // below, and be back once this is undone. Those that are too many are read without a lock, because `OFFSET` would lock all before them, and
        // left out if another change of the account is dropping them.
        let new = sqlx::query(
            "WITH old AS MATERIALIZED (
               SELECT key_sha256 AS key FROM done_changes 
                WHERE user_id = $1 AND key_sha256 <> $2 ORDER BY at DESC OFFSET $4 LIMIT $5
             ), free AS MATERIALIZED (
               SELECT key_sha256 AS key FROM done_changes
                WHERE user_id = $1 AND key_sha256 IN (SELECT key FROM old)
                  FOR UPDATE SKIP LOCKED
             ), dropped AS (
               DELETE FROM done_changes WHERE user_id = $1 AND key_sha256 IN (SELECT key FROM free)
             )
             INSERT INTO done_changes (user_id, key_sha256, request_sha256) VALUES ($1, $2, $3)
             ON CONFLICT (key_sha256, user_id) DO NOTHING",
        )
        .bind(user.0)
        .bind(key.as_slice())
        .bind(request.as_slice())
        .bind(KEPT - 1)
        .bind(DROPPED)
        .execute(&mut *conn)
        .await;
        let new = new.map_err(|error| match is_locked(&error) {
            true => {
                let error = anyhow::Error::from(error);
                DbError::OutcomeUnknown(error.context("the same change is still being made"))
            }
            false => error.into(),
        })?;
        if new.rows_affected() == 1 {
            return Ok(Self { user, key });
        }
        // By another statement, because the one above does not see what it waited for.
        Err(answer::refusal(conn, user, &key, &request).await?.into())
    }

    /// Adds what the change has made.
    pub(crate) async fn note(
        self,
        conn: &mut PgConnection,
        made: Made,
        workspace: Option<WorkspaceId>,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "UPDATE done_changes SET made_kind = $3, made_id = $4, made_in = $5, made_count = $6
              WHERE user_id = $1 AND key_sha256 = $2",
        )
        .bind(self.user.0)
        .bind(self.key.as_slice())
        .bind(made.kind())
        .bind(made.id())
        .bind(workspace.map(|workspace| workspace.0))
        .bind(i32::try_from(made.count()).unwrap_or(i32::MAX))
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
    )
    .in_field(CHANGE_KEY);
}
