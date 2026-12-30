//! Properties, and what pages have of them.
//!
//! A property belongs to the workspace or to one database, and a page has at most one value of each. Whoever
//! can read a page that has a value of a property knows that property. A member who is no guest knows those
//! of the workspace besides, and whoever can read a database knows its columns.
//!
//! Tags are the options of one property of the workspace, and what `crate::tags` does to a page it does
//! through here.

use zettel_api::{PropertyId, ValueEdit, ValueNow};

use crate::tree::LivePage;
use crate::write::WorkspaceTx;
use crate::{DbError, NotBuilt};

/// Changes what `page` has of `property`, in the transaction of the caller, and says what the cell holds
/// then. The caller has read under the lock that it may edit the page.
///
/// It is the only function that writes a value: a new row with values, a row that is dragged into a group
/// and labels that an import brings in all come here. It tells whoever approves, has search read the page
/// again where a text changed, and signals [`WorkspaceSignal::Values`](crate::WorkspaceSignal::Values).
///
/// # Errors
///
/// Refuses an edit that does not fit the kind of the property, a property that the caller does not know, and
/// a text that is not the one that was expected.
pub async fn change_value(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    property: PropertyId,
    edit: &ValueEdit,
) -> Result<ValueNow, DbError> {
    let _ = (tx, page, property, edit);
    Err(DbError::Internal(NotBuilt.into()))
}
