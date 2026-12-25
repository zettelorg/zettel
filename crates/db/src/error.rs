//! Why a database operation failed, in terms a caller can act on.

/// A failed database operation. The underlying errors are opaque causes for
/// the log; no variant's message contains text from Postgres.
#[derive(Debug, thiserror::Error)]
pub enum DbError {
    /// The database could not be reached in time (pool timeout, connection
    /// refused, connection lost). Retrying later can succeed.
    #[error("database unavailable")]
    Unavailable(#[source] anyhow::Error),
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
    /// Any other failure: a query error, a row that violates an invariant, or
    /// a violated constraint that [`Constraint`] does not list.
    #[error("database operation failed")]
    Internal(#[source] anyhow::Error),
}

/// A constraint in the schema that a caller's data can violate.
///
/// Constraints that only a bug can violate (a generated key, say) are left
/// out on purpose, so they surface as [`DbError::Internal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Constraint {
    /// `items.name` is trimmed and 1 to 200 characters long.
    ItemName,
}

impl Constraint {
    /// Looks a constraint up by its table and its name in the Postgres
    /// catalog. The name alone is not enough: Postgres keeps the names of
    /// check and foreign-key constraints unique per table only.
    fn from_catalog(table: &str, name: &str) -> Option<Self> {
        match (table, name) {
            ("items", "items_name_check") => Some(Self::ItemName),
            _ => None,
        }
    }

    /// A fixed explanation that is safe to show to a client.
    #[must_use]
    pub fn message(self) -> &'static str {
        match self {
            Self::ItemName => "item name must be 1 to 200 characters, without spaces at either end",
        }
    }
}

impl From<sqlx::Error> for DbError {
    fn from(error: sqlx::Error) -> Self {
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

/// Connection-level failures, as opposed to errors returned by a query.
fn is_unavailable(error: &sqlx::Error) -> bool {
    matches!(
        error,
        sqlx::Error::PoolTimedOut | sqlx::Error::PoolClosed | sqlx::Error::Io(_)
    )
}
