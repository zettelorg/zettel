//! The answer of a function whose signature is settled and that is not written yet.

use anyhow::anyhow;

use crate::DbError;

pub(crate) fn not_built<T>() -> Result<T, DbError> {
    Err(DbError::Internal(anyhow!("this is not built yet")))
}
