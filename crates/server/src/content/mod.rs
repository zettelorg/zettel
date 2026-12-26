//! What is on a page, for programs: as blocks and as Markdown.

mod backlinks;
mod blocks;
mod markdown;
mod recovery;

use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::AppState;

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(blocks::get_page_blocks, blocks::write_page_blocks))
        .routes(routes!(markdown::read_page, markdown::write_page))
        .routes(routes!(recovery::get_page_recovery))
        .routes(routes!(recovery::recover_page))
        .routes(routes!(backlinks::list_page_backlinks))
}
