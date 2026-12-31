//! Which pages a change of several is about. The address names none, so the line of the program learns it from the body,
//! before the change begins: whoever made the token reads it also of what was refused, or was never answered.

use zettel_api::{PageId, SeveralPages};
use zettel_db::Scope;

use crate::AppState;
use crate::app_error::AppError;

/// Adds to the line of a program which page the request names, or how many. Every route that takes `page_ids` and changes
/// something calls this as soon as it has read them. Somebody at a browser has no line.
pub(crate) async fn name_pages(
    state: &AppState,
    scope: &Scope,
    page_ids: &[PageId],
) -> Result<(), AppError> {
    let pages = SeveralPages::try_from(page_ids.to_vec())?;
    Ok(state.db().name_activity(scope, &pages).await?)
}
