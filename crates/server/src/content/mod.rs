//! What is on a page, for programs: as blocks and as Markdown.

mod backlinks;
mod blocks;
mod copies;
mod markdown;
mod memory;
mod names;
mod recovery;
mod refused;
mod stored;
#[cfg(test)]
mod testing;
mod writing;

use axum::extract::DefaultBodyLimit;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use zettel_api::WIRE_LIMITS;

pub(crate) use copies::duplicate;
pub(crate) use memory::ContentTurns;

use crate::AppState;

/// Whether this operation is one of [`whole_pages`] that takes one.
pub(crate) fn is_whole_page(id: &str) -> bool {
    ["write_page_blocks", "write_page"].contains(&id)
}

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
