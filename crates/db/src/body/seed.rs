//! Pages that begin with content.

use super::{NewBody, Writer};
use crate::DbError;
use crate::stub::not_built;
use crate::tree::LivePage;
use crate::write::WorkspaceTx;

/// Stores the first document of a page that was made in the same transaction, with its projection and its
/// links to pages that are there. The page announces itself.
///
/// # Errors
///
/// Fails if a query fails, the page is of another transaction, or `writer` is not the newest.
pub async fn seed_body(
    tx: &mut WorkspaceTx,
    _writer: &Writer,
    page: &LivePage,
    _new: &NewBody,
) -> Result<(), DbError> {
    page.belongs_to(tx)?;
    not_built()
}
