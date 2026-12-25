//! The typed error every fallible handler returns.
//!
//! Classification (which variant) is separate from presentation (the single
//! conversion to [`ApiError`] below), so the wire format can change in one
//! place without touching any handler.

use axum::extract::rejection::JsonRejection;
use axum::response::{IntoResponse, Response};
use zettel_api::ApiErrorCode;
use zettel_db::DbError;

use crate::ApiError;

/// Why a request failed.
#[derive(Debug, thiserror::Error)]
pub(crate) enum AppError {
    /// The client sent something unacceptable: a body that is not JSON, or
    /// JSON that fails validation (e.g. an empty item name). Always 400.
    #[error("{0}")]
    BadRequest(String),
    /// A database operation failed. The status depends on how: see the
    /// conversion to [`ApiError`].
    #[error(transparent)]
    Database(#[from] DbError),
}

impl From<JsonRejection> for AppError {
    fn from(rejection: JsonRejection) -> Self {
        // `body_text` names the offending field and the validation message,
        // e.g. "...: name: item name must not be empty at line 1 column 12".
        Self::BadRequest(rejection.body_text())
    }
}

// The one place that decides what an error looks like on the wire: every
// variant becomes an `ApiError`, i.e. a typed `ApiErrorBody`. Server-side
// failures are logged with their cause and sent with a fixed message, so
// internals never reach the client.
impl From<AppError> for ApiError {
    fn from(error: AppError) -> Self {
        match error {
            AppError::BadRequest(message) => Self::bad_request(message),
            AppError::Database(DbError::Unavailable(cause)) => {
                tracing::error!(error = ?cause, "database unavailable");
                Self::new(ApiErrorCode::Unavailable, "database unavailable")
            }
            // The DTO validation should make these unreachable; if one fires
            // anyway, the input was still the client's. `%cause`, not
            // `?cause`: only `Display` is sure to leave the rejected row out.
            AppError::Database(DbError::Constraint { constraint, cause }) => {
                tracing::warn!(?constraint, error = %cause, "a constraint rejected the request");
                Self::bad_request(constraint.message())
            }
            AppError::Database(DbError::Internal(cause)) => {
                tracing::error!(error = ?cause, "request failed");
                Self::internal()
            }
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        ApiError::from(self).into_response()
    }
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::Mutex;

    use zettel_db::Constraint;

    use super::*;

    fn sent(error: DbError) -> ApiError {
        AppError::from(error).into()
    }

    /// Like a Postgres error: `Debug` holds the rejected row, `Display` does not.
    #[derive(Debug, thiserror::Error)]
    #[error("violates check constraint \"items_name_check\"")]
    struct Rejected {
        detail: &'static str,
    }

    /// Runs `f` and returns what it logged. The pipe's writer goes away with
    /// the subscriber, so the read ends.
    fn logged(f: impl FnOnce()) -> String {
        let (reader, writer) = io::pipe().unwrap();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(Mutex::new(writer))
            .with_ansi(false)
            .finish();
        tracing::subscriber::with_default(subscriber, f);
        io::read_to_string(reader).unwrap()
    }

    #[test]
    fn a_constraint_violation_is_a_logged_400_with_its_fixed_message() {
        let constraint = Constraint::ItemName;
        let cause = Rejected {
            detail: "Failing row contains (secret).",
        };
        assert!(format!("{cause:?}").contains(cause.detail));
        let log = logged(|| {
            let error = DbError::Constraint {
                constraint,
                cause: cause.into(),
            };
            assert_eq!(sent(error), ApiError::bad_request(constraint.message()));
        });
        assert!(log.contains("WARN"), "{log}");
        assert!(log.contains("violates check constraint"), "{log}");
        assert!(!log.contains("secret"), "{log}");
    }

    #[test]
    fn database_causes_are_never_sent() {
        let cause = || anyhow::anyhow!("relation \"secret\" does not exist");
        assert_eq!(sent(DbError::Internal(cause())), ApiError::internal());
        assert_eq!(
            sent(DbError::Unavailable(cause())),
            ApiError::new(ApiErrorCode::Unavailable, "database unavailable")
        );
    }
}
