//! The typed error every fallible handler returns.
//!
//! Classification (which variant) is separate from presentation (the single
//! `IntoResponse` impl at the bottom), so the wire format can change in one
//! place without touching any handler.

use axum::extract::rejection::JsonRejection;
use axum::response::{IntoResponse, Response};
use zettel_api::ApiErrorCode;

use crate::ApiError;

/// Why a request failed.
#[derive(Debug, thiserror::Error)]
pub(crate) enum AppError {
    /// The client sent something unacceptable: a body that is not JSON, or
    /// JSON that fails validation (e.g. an empty item name). Always 400.
    #[error("{0}")]
    BadRequest(String),
    /// The database could not be reached in time (pool timeout, connection
    /// refused, connection lost). 503: retrying later can succeed.
    #[error("database unavailable")]
    DatabaseUnavailable(#[source] sqlx::Error),
    /// Any other failure: a query error, a row that violates an invariant.
    /// 500, and the details are logged rather than sent to the client.
    #[error("internal error")]
    Internal(#[source] anyhow::Error),
}

impl From<JsonRejection> for AppError {
    fn from(rejection: JsonRejection) -> Self {
        // `body_text` names the offending field and the validation message,
        // e.g. "...: name: item name must not be empty at line 1 column 12".
        Self::BadRequest(rejection.body_text())
    }
}

impl From<sqlx::Error> for AppError {
    fn from(error: sqlx::Error) -> Self {
        if is_unavailable(&error) {
            return Self::DatabaseUnavailable(error);
        }
        let violates_constraint = error.as_database_error().is_some_and(|db| {
            db.is_check_violation() || db.is_unique_violation() || db.is_foreign_key_violation()
        });
        if violates_constraint {
            // The DTO validation should make these unreachable; if one fires
            // anyway, the input was still the client's.
            return Self::BadRequest(error.to_string());
        }
        Self::Internal(error.into())
    }
}

/// Connection-level failures, as opposed to errors returned by a query.
fn is_unavailable(error: &sqlx::Error) -> bool {
    matches!(
        error,
        sqlx::Error::PoolTimedOut | sqlx::Error::PoolClosed | sqlx::Error::Io(_)
    )
}

// The one place that decides what an error looks like on the wire: every
// variant becomes an `ApiError`, i.e. a typed `ApiErrorBody`. Server-side
// failures are logged with their cause and sent with a fixed message, so
// internals never reach the client.
impl From<AppError> for ApiError {
    fn from(error: AppError) -> Self {
        match error {
            AppError::BadRequest(message) => Self::bad_request(message),
            AppError::DatabaseUnavailable(_) => {
                tracing::error!(error = ?anyhow::Error::from(error), "database unavailable");
                Self::new(ApiErrorCode::Unavailable, "database unavailable")
            }
            AppError::Internal(_) => {
                tracing::error!(error = ?anyhow::Error::from(error), "request failed");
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
