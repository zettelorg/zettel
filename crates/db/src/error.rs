//! Why a database operation failed, in terms a caller can act on.

use std::borrow::Cow;

use sqlx::postgres::{PgDatabaseError, PgSeverity};
use zettel_api::ApiErrorCode;

use crate::Named;

/// A failed database operation. The underlying errors are opaque causes for
/// the log; no variant's message contains text from Postgres.
#[derive(Debug, thiserror::Error)]
pub enum DbError {
    /// The database could not be reached in time (pool timeout, connection
    /// refused, connection lost), or it gave up waiting for a lock. Retrying
    /// later can succeed.
    #[error("database unavailable")]
    Unavailable(#[source] anyhow::Error),
    /// The change was sent to be committed, and no answer came. It may be stored, now or in a moment, or
    /// not. Doing it again could do it twice.
    #[error("it is not known whether this was stored")]
    OutcomeUnknown(#[source] anyhow::Error),
    /// The data broke a rule the schema enforces.
    #[error("{}", .constraint.message())]
    Constraint {
        /// Which rule.
        constraint: Constraint,
        /// What Postgres said, for the log. Its `Display` names the table and
        /// the constraint. Its alternate `Debug` (`{:#?}`) also holds the
        /// rejected row, which is user data, so log it with `Display`.
        #[source]
        cause: anyhow::Error,
    },
    /// The request is well formed, but the current state or the caller's
    /// rights do not allow it.
    #[error("{}", .0.message)]
    Refused(Refusal),
    /// The same about some of the things that the request names, and it says which.
    #[error("{}", .named.says(*.refusal))]
    RefusedNamed { refusal: Refusal, named: Named },
    /// Any other failure: a query error, a row that violates an invariant, or
    /// a violated constraint that [`Constraint`] does not list.
    #[error("database operation failed")]
    Internal(#[source] anyhow::Error),
}

/// A refusal, as the client gets to see it. The message is fixed text, so it
/// cannot tell the caller anything the code does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refusal {
    pub code: ApiErrorCode,
    pub message: &'static str,
    /// The part of the request that has to change, in its own words. Every refusal with the code `bad_request` has one: the
    /// tests of the server hold every answer to that.
    pub field: Option<&'static str>,
}

impl Refusal {
    #[must_use]
    pub const fn new(code: ApiErrorCode, message: &'static str) -> Self {
        Self {
            code,
            message,
            field: None,
        }
    }

    /// The same about one part of the request.
    #[must_use]
    pub const fn in_field(self, field: &'static str) -> Self {
        Self {
            field: Some(field),
            ..self
        }
    }
}

impl From<Refusal> for DbError {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}

/// A constraint in the schema that a caller's data can violate.
///
/// Constraints that only a bug can violate (a generated key, say) are left
/// out on purpose, so they surface as [`DbError::Internal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Constraint {
    /// `users.email` is unique.
    EmailTaken,
    /// `workspaces.slug` is unique.
    SlugTaken,
    /// Two groups of a workspace may not differ in case only.
    GroupNameTaken,
    /// Only members of the workspace can be in its groups.
    GroupMemberUnknown,
    /// The group was deleted, or belongs to another workspace.
    GroupUnknown,
    /// Pages are shared with members of the workspace only.
    GranteeUnknown,
    /// Pages are shared with groups of the workspace only.
    GranteeGroupUnknown,
    /// The page was deleted for good, or belongs to another workspace.
    PageUnknown,
    /// Only members of the workspace have favourites and recent pages in it.
    MemberUnknown,
    /// Two tags of a workspace may not differ in case only.
    TagNameTaken,
    /// The tag was deleted, or belongs to another workspace.
    TagUnknown,
    /// One import runs at a time in a workspace.
    ImportRunning,
    /// Everybody has one import at most that is not started yet.
    ImportPrepared,
}

impl Constraint {
    /// Every constraint that is listed: its table, its name in the Postgres catalog, and the
    /// variant. The name alone is not enough: Postgres keeps the names of check and foreign-key
    /// constraints unique per table only.
    ///
    /// `tests/catalog.rs` looks each of them up, so renaming one in a migration fails a test
    /// instead of turning a clear refusal into a 500.
    pub const KNOWN: [(&str, &str, Self); 15] = [
        ("users", "users_email_key", Self::EmailTaken),
        ("workspaces", "workspaces_slug_key", Self::SlugTaken),
        ("groups", "groups_name_key", Self::GroupNameTaken),
        (
            "group_members",
            "group_members_member_fkey",
            Self::GroupMemberUnknown,
        ),
        (
            "group_members",
            "group_members_group_fkey",
            Self::GroupUnknown,
        ),
        (
            "access_grants",
            "access_grants_member_fkey",
            Self::GranteeUnknown,
        ),
        (
            "access_grants",
            "access_grants_group_fkey",
            Self::GranteeGroupUnknown,
        ),
        (
            "page_favorites",
            "page_favorites_page_fkey",
            Self::PageUnknown,
        ),
        (
            "page_favorites",
            "page_favorites_member_fkey",
            Self::MemberUnknown,
        ),
        ("page_visits", "page_visits_page_fkey", Self::PageUnknown),
        (
            "page_visits",
            "page_visits_member_fkey",
            Self::MemberUnknown,
        ),
        (
            "property_options",
            "property_options_name_key",
            Self::TagNameTaken,
        ),
        (
            "property_values",
            "property_values_option_fkey",
            Self::TagUnknown,
        ),
        ("imports", "imports_one_running", Self::ImportRunning),
        ("imports", "imports_one_prepared", Self::ImportPrepared),
    ];

    fn from_catalog(table: &str, name: &str) -> Option<Self> {
        Self::KNOWN
            .into_iter()
            .find(|(known_table, known_name, _)| (*known_table, *known_name) == (table, name))
            .map(|(_, _, constraint)| constraint)
    }

    /// The same answer as for a violation, for whoever finds out before Postgres does.
    pub(crate) fn refusal(self) -> Refusal {
        Refusal::new(self.code(), self.message())
    }

    /// The field of the request that has to change, where there is one.
    #[must_use]
    pub fn field(self) -> Option<&'static str> {
        match self {
            Self::EmailTaken => Some("email"),
            Self::SlugTaken => Some("slug"),
            Self::GroupNameTaken | Self::TagNameTaken => Some("name"),
            Self::GroupMemberUnknown
            | Self::GroupUnknown
            | Self::GranteeUnknown
            | Self::GranteeGroupUnknown
            | Self::PageUnknown
            | Self::MemberUnknown
            | Self::TagUnknown
            | Self::ImportRunning
            | Self::ImportPrepared => None,
        }
    }

    /// What a client is told about a violation.
    #[must_use]
    pub fn code(self) -> ApiErrorCode {
        match self {
            Self::EmailTaken => ApiErrorCode::EmailTaken,
            Self::SlugTaken => ApiErrorCode::SlugTaken,
            Self::GroupNameTaken | Self::TagNameTaken => ApiErrorCode::Conflict,
            Self::ImportRunning | Self::ImportPrepared => ApiErrorCode::ImportRunning,
            Self::GroupMemberUnknown
            | Self::GroupUnknown
            | Self::GranteeUnknown
            | Self::GranteeGroupUnknown
            | Self::PageUnknown
            | Self::MemberUnknown
            | Self::TagUnknown => ApiErrorCode::NotFound,
        }
    }

    /// A fixed explanation that is safe to show to a client.
    #[must_use]
    pub fn message(self) -> &'static str {
        match self {
            Self::EmailTaken => "an account with this email already exists",
            Self::SlugTaken => "this workspace address is taken",
            Self::GroupNameTaken => "a group with this name already exists",
            Self::GroupMemberUnknown | Self::GranteeUnknown | Self::MemberUnknown => {
                "no such member"
            }
            Self::PageUnknown => "no such page",
            Self::GroupUnknown | Self::GranteeGroupUnknown => "no such group",
            Self::TagNameTaken => "a tag with this name already exists",
            Self::TagUnknown => "no such tag",
            Self::ImportRunning => "another import is running in this workspace",
            Self::ImportPrepared => "you already have an import that waits for you",
        }
    }
}

impl From<sqlx::Error> for DbError {
    fn from(error: sqlx::Error) -> Self {
        if let Some(room) = lacks_room(&error) {
            return Self::Unavailable(anyhow::Error::from(error).context(room));
        }
        if is_unavailable(&error) {
            return Self::Unavailable(error.into());
        }
        let constraint = error
            .as_database_error()
            .and_then(|db| Constraint::from_catalog(db.table()?, db.constraint()?));
        match constraint {
            Some(constraint) => Self::Constraint {
                constraint,
                cause: error.into(),
            },
            None => Self::Internal(error.into()),
        }
    }
}

impl DbError {
    /// Whether nothing was stored, for sure.
    #[must_use]
    pub fn has_stored_nothing(&self) -> bool {
        match self {
            Self::OutcomeUnknown(_) => false,
            Self::Unavailable(_)
            | Self::Constraint { .. }
            | Self::Refused(_)
            | Self::RefusedNamed { .. }
            | Self::Internal(_) => true,
        }
    }

    /// Whether Postgres could not read what it had stored, see [`is_corrupted`].
    pub(crate) fn is_corruption(&self) -> bool {
        self.internal().is_some_and(is_corrupted)
    }

    pub(crate) fn is_caused_by<E: std::error::Error + Send + Sync + 'static>(&self) -> bool {
        self.internal::<E>().is_some()
    }

    /// The error of this type that an internal one was made from.
    fn internal<E: std::error::Error + Send + Sync + 'static>(&self) -> Option<&E> {
        match self {
            Self::Internal(cause) => cause.downcast_ref(),
            Self::Unavailable(_)
            | Self::OutcomeUnknown(_)
            | Self::Constraint { .. }
            | Self::Refused(_)
            | Self::RefusedNamed { .. } => None,
        }
    }

    /// Whether Postgres undid the transaction only because of what others were doing at the same
    /// time, so that the same work can succeed at once.
    pub(crate) fn is_retryable(&self) -> bool {
        self.passing()
            .and_then(sql_state)
            .is_some_and(|state| RETRYABLE.contains(&state.as_ref()))
    }

    /// Whether the connection was lost in the middle of the work. A lost `COMMIT` of a change is
    /// [`DbError::OutcomeUnknown`] instead, so what this is about can be done again: on another connection.
    #[must_use]
    pub fn is_lost_connection(&self) -> bool {
        self.passing().is_some_and(is_lost)
    }

    /// What the database or the way to it said that could not do the work at that moment. Nothing, if somebody here
    /// gave up waiting for it.
    fn passing(&self) -> Option<&sqlx::Error> {
        match self {
            Self::Unavailable(cause) => cause.downcast_ref(),
            Self::OutcomeUnknown(_)
            | Self::Constraint { .. }
            | Self::Refused(_)
            | Self::RefusedNamed { .. }
            | Self::Internal(_) => None,
        }
    }
}

impl DbError {
    /// Whether Postgres has given up a statement because it took longer than it may: `query_canceled`.
    pub(crate) fn took_too_long(&self) -> bool {
        self.passing()
            .and_then(sql_state)
            .is_some_and(|state| state == "57014")
    }
}

/// `deadlock_detected` and `serialization_failure`.
const RETRYABLE: [&str; 2] = ["40P01", "40001"];

/// Answers of a server that is alive but could not do the work now: a full connection table,
/// `lock_not_available`, `query_canceled` (the statement timeout), an idle transaction that was
/// ended, a server that is starting or stopping, and `read_only_sql_transaction` of one that was just replaced by
/// another.
const TEMPORARY: [&str; 8] = [
    "53300", "55P03", "57014", "25P03", "57P01", "57P02", "57P03", "25006",
];

/// Postgres has no room to work in. Nothing is wrong with what was asked, and somebody has to make room, so the log
/// says which it is.
fn lacks_room(error: &sqlx::Error) -> Option<&'static str> {
    match sql_state(error)?.as_ref() {
        "53100" => Some("the disk of the database is full"),
        "53200" => Some("the database has no memory left"),
        _ => None,
    }
}

/// `admin_shutdown` and `crash_shutdown`, with which Postgres ends a session. Class 08 is `connection_exception`.
const ENDED: [&str; 2] = ["57P01", "57P02"];

/// Whether the connection is gone. Whatever was open on it is undone, if its `COMMIT` was not sent.
fn is_lost(error: &sqlx::Error) -> bool {
    match sql_state(error) {
        Some(state) => state.starts_with("08") || ENDED.contains(&state.as_ref()),
        None => matches!(error, sqlx::Error::Io(_)),
    }
}

/// Whether Postgres could not read what it had stored: `data_corrupted`. A part of a long value is missing,
/// or a page of a table is not what was written.
pub(crate) fn is_corrupted(error: &sqlx::Error) -> bool {
    sql_state(error).is_some_and(|state| state == "XX001")
}

/// Whether the storage of the database is damaged, in a table or in an index: also `index_corrupted`, and what
/// the system says of a disk that fails, `io_error` and `undefined_file`.
pub(crate) fn is_damaged_storage(error: &sqlx::Error) -> bool {
    let states = ["XX002", "58030", "58P01"];
    is_corrupted(error) || sql_state(error).is_some_and(|state| states.contains(&state.as_ref()))
}

/// Whether somebody else has what this asked for: `lock_not_available`.
pub(crate) fn is_locked(error: &sqlx::Error) -> bool {
    sql_state(error).is_some_and(|state| state == "55P03")
}

/// What Postgres says when it has undone a transaction in its `COMMIT`, by class: a value or a constraint that
/// was checked only then, a function of a trigger that failed, a deadlock, and no room on the disk or in the
/// memory for the work before the end.
const UNDOING: [&str; 6] = ["22", "23", "40", "42", "53", "P0"];

/// `statement_completion_unknown`, which is of class 40 and says the opposite.
const NOT_KNOWN: &str = "40003";

/// Whether this answer to a `COMMIT` is certain to mean that nothing was stored.
///
/// Whatever is not known to say so is open, above all an error of the disk: Postgres starts again after it,
/// and if the record of the commit got there all the same, it counts. The same goes for every error that ends
/// the session or the server, whatever its code.
pub(crate) fn is_undone(error: &sqlx::Error) -> bool {
    let Some(error) = error.as_database_error() else {
        return false;
    };
    let ends_more = error
        .try_downcast_ref::<PgDatabaseError>()
        .is_none_or(|error| error.severity() != PgSeverity::Error);
    let says_so = |state: Cow<'_, str>| {
        state != NOT_KNOWN && UNDOING.iter().any(|class| state.starts_with(class))
    };
    !ends_more && error.code().is_some_and(says_so)
}

fn sql_state(error: &sqlx::Error) -> Option<Cow<'_, str>> {
    error.as_database_error().and_then(|db| db.code())
}

/// Failures of the connection or of the moment, as opposed to errors in a query.
pub(crate) fn is_unavailable(error: &sqlx::Error) -> bool {
    match sql_state(error) {
        Some(state) => {
            // Class 08 is `connection_exception`.
            state.starts_with("08")
                || lacks_room(error).is_some()
                || TEMPORARY.contains(&state.as_ref())
                || RETRYABLE.contains(&state.as_ref())
        }
        None => matches!(
            error,
            sqlx::Error::PoolTimedOut
                | sqlx::Error::PoolClosed
                | sqlx::Error::Io(_)
                | sqlx::Error::Protocol(_)
                | sqlx::Error::WorkerCrashed
        ),
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Context as _, Result};
    use zettel_test_support::TestDb;

    use super::*;

    /// The error that Postgres gives with this code.
    async fn raised(db: &TestDb, state: &str) -> Result<sqlx::Error> {
        let raise =
            "DO $$ BEGIN RAISE EXCEPTION 'x' USING ERRCODE = current_setting('test.state'); END $$";
        let mut conn = db.pool().acquire().await?;
        sqlx::query("SELECT set_config('test.state', $1, false)")
            .bind(state)
            .execute(&mut *conn)
            .await?;
        let error = sqlx::query(raise).execute(&mut *conn).await.err();
        error.context("it did not fail")
    }

    #[tokio::test]
    async fn only_an_error_that_says_so_means_that_nothing_was_stored() -> Result<()> {
        let db = TestDb::new().await?;
        for (state, certain) in [
            ("23503", true),
            ("40001", true),
            ("40P01", true),
            ("53100", true), // disk_full
            ("P0001", true),
            ("40003", false),
            ("57014", false), // query_canceled: it may come after the commit
            ("58030", false), // io_error
            ("57P02", false), // crash_shutdown
            ("08006", false),
            ("XX000", false),
        ] {
            let error = raised(&db, state).await?;
            assert_eq!(sql_state(&error).as_deref(), Some(state));
            assert_eq!(is_undone(&error), certain, "{state}");
        }
        assert!(!is_undone(&sqlx::Error::WorkerCrashed));
        db.close().await
    }

    /// Somebody has to make room, and until then everything can be asked again.
    #[tokio::test]
    async fn what_passes_is_no_bug_and_only_a_lost_connection_is_one() -> Result<()> {
        let db = TestDb::new().await?;
        for (state, words, is_lost) in [
            ("53100", "the disk of the database is full", false),
            ("53200", "the database has no memory left", false),
            ("25006", "", false),
            ("40P01", "", false),
            ("55P03", "", false),
            ("08006", "", true),
            ("57P01", "", true),
        ] {
            let error = DbError::from(raised(&db, state).await?);
            assert_eq!(error.is_lost_connection(), is_lost, "{state}");
            assert_eq!(error.is_retryable(), state == "40P01", "{state}");
            let DbError::Unavailable(cause) = error else {
                anyhow::bail!("{state} is {error:?}");
            };
            assert!(cause.to_string().contains(words), "{state}: {cause}");
        }
        // Whoever waited for these has waited long enough.
        for error in [sqlx::Error::PoolTimedOut, sqlx::Error::PoolClosed] {
            assert!(!DbError::from(error).is_lost_connection());
        }
        db.close().await
    }

    /// The code alone would be certain. But the session has ended, and with it perhaps the server.
    #[tokio::test]
    async fn an_error_that_ends_the_session_is_open_whatever_its_code() -> Result<()> {
        let db = TestDb::new().await?;
        let mut conn = db.pool().acquire().await?;
        sqlx::raw_sql("SET exit_on_error = on")
            .execute(&mut *conn)
            .await?;
        let raise = "DO $$ BEGIN RAISE EXCEPTION 'x' USING ERRCODE = 'disk_full'; END $$";
        let error = sqlx::query(raise).execute(&mut *conn).await.err();
        let error = error.context("it did not fail")?;
        assert_eq!(sql_state(&error).as_deref(), Some("53100"));
        assert!(!is_undone(&error), "{error:?}");
        drop(conn);
        db.close().await
    }
}
