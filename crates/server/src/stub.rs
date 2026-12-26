//! The answer of a route whose shape is settled but whose work is not written yet.

use crate::app_error::AppError;

/// Every caller has its final extractors and documentation, so only its body changes later.
pub(crate) fn not_built() -> AppError {
    AppError::Internal(anyhow::anyhow!("this route is not built yet"))
}
