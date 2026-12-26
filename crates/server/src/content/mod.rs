//! What is on a page, for programs: as blocks and as Markdown.

mod backlinks;
mod blocks;
mod markdown;
mod recovery;

use axum::extract::DefaultBodyLimit;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use zettel_api::WIRE_LIMITS;

use crate::AppState;

/// The routes that take the whole content of a page, which may be larger than other requests.
fn whole_pages() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(blocks::get_page_blocks, blocks::write_page_blocks))
        .routes(routes!(markdown::read_page, markdown::write_page))
        .layer(DefaultBodyLimit::max(WIRE_LIMITS.body_request_bytes))
}

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    whole_pages()
        .routes(routes!(recovery::get_page_recovery))
        .routes(routes!(recovery::recover_page))
        .routes(routes!(backlinks::list_page_backlinks))
}
