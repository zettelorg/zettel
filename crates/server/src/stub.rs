//! The answer of a route whose shape is settled but whose work is not written yet.

use crate::app_error::AppError;

/// Marks the response of such a route, in its extensions, which are not sent. Without it a test
/// could not tell a stub from a handler that fails.
#[derive(Debug, Clone, Copy)]
pub struct NotBuilt;

/// Every caller has its final extractors and documentation, so only its body changes later.
pub(crate) fn not_built() -> AppError {
    AppError::NotBuilt
}
