//! The pages of a workspace, as a tree.

mod change;
mod page_tree;
mod read;
mod several;
mod trash;

use serde::Deserialize;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use zettel_api::PageId;

use crate::AppState;

/// `{page_id}` in the path, with the workspace left to `Scoped`.
#[derive(Debug, Deserialize)]
pub(crate) struct PagePath {
    pub(crate) page_id: PageId,
}

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(read::list_page_tree))
        .routes(routes!(page_tree::get_page_tree))
        .routes(routes!(read::list_pages, change::create_page))
        .routes(routes!(
            read::get_page,
            change::change_page,
            trash::delete_page
        ))
        .routes(routes!(change::move_page))
        .routes(routes!(change::duplicate_page))
        .routes(routes!(trash::trash_page))
        .routes(routes!(trash::restore_page))
        .routes(routes!(trash::list_trashed_pages, several::trash_pages))
        .routes(routes!(several::move_pages))
        .routes(routes!(several::restore_pages))
}
