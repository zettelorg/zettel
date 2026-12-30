//! Showing a file at the end of its page, for whoever has put it there.

use zettel_api::{PageId, StoredFile};
use zettel_collab::{EditMakes, Receipt};
use zettel_db::{PageAccess, Scope};
use zettel_doc::markdown::file_block;

use super::refused::cannot_write;
use super::writing::{Expected, Writing};
use crate::AppState;
use crate::app_error::AppError;

/// Lets somebody at the page that is to show a file of theirs. It refuses what [`show`] would refuse whatever the file is,
/// before one is stored for it: a page that they may not edit or that is in the trash, and a request whose change was made
/// before.
pub(crate) async fn may_show(
    state: &AppState,
    scope: &Scope,
    page: PageId,
) -> Result<PageAccess, AppError> {
    let db = state.db();
    let page = db.text_to_change(scope, page).await?;
    if state.collab().store().is_none() {
        return Err(cannot_write());
    }
    db.is_new_edit(scope).await?;
    Ok(page)
}

/// Adds the block for a file to the end of its page, by the name of the change that the caller asks for. It answers once
/// that is stored.
pub(crate) async fn show(
    state: &AppState,
    page: &PageAccess,
    file: &StoredFile,
) -> Result<(), AppError> {
    let scope = page.scope();
    let receipt = Receipt {
        makes: Some(EditMakes::File(file.id)),
        ..scope.receipt()
    };
    let page = Writing::begin_with(state, scope, page.page_id(), receipt).await?;
    page.add(vec![file_block(file)], None, Expected::Any)
        .await?;
    Ok(())
}
