//! The answer of a function whose signature is settled and that is not written yet.

use crate::DbError;

/// The cause of an error that only means that something is not written yet. The server marks its answer with
/// it, so that a test can tell a stub from what fails.
#[derive(Debug, Clone, Copy, thiserror::Error)]
#[error("this is not built yet")]
pub struct NotBuilt;

pub(crate) fn not_built<T>() -> Result<T, DbError> {
    Err(DbError::Internal(NotBuilt.into()))
}
