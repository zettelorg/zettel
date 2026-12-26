//! The answer of a route whose shape is settled but whose work is not written yet.

use zettel_db::NotBuilt;

use crate::app_error::AppError;

/// Every caller has its final extractors and documentation, so only its body changes later.
///
/// The response is marked with [`NotBuilt`], in its extensions, which are not sent. Without it a test could
/// not tell a stub from a handler that fails. So is the one of a handler that is written, while a function
/// of the database that it calls is not.
pub(crate) fn not_built() -> AppError {
    AppError::Internal(NotBuilt.into())
}
