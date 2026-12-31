//! What is on a page, for programs: as blocks and as Markdown.

mod backlinks;
mod blocks;
mod copies;
mod first;
mod incoming;
mod markdown;
mod marking;
mod memory;
mod names;
mod reading;
mod recovery;
mod refused;
mod restoring;
mod share;
mod showing;
mod stored;
#[cfg(test)]
pub(crate) mod testing;
mod versions;
mod with_files;
mod writing;

use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

pub(crate) use copies::duplicate;
pub(crate) use first::{create, first_document_with_threads};
pub(crate) use incoming::name_text;
pub(crate) use markdown::parsed;
pub(crate) use marking::{Words, start_thread_on, take_off};
pub(crate) use memory::{Claim, ContentTurns, PATIENCE as MEMORY_PATIENCE};
pub(crate) use names::NameBook;
pub(crate) use share::for_visitor;
pub(crate) use showing::{may_show, show};
pub(crate) use stored::{Content, Found, read_for_export};

use crate::AppState;

/// Whether this operation takes the whole text of a page, as an [`incoming::PageText`].
pub(crate) fn is_whole_page(id: &str) -> bool {
    ["write_page_blocks", "write_page"].contains(&id)
}

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(blocks::get_page_blocks, blocks::write_page_blocks))
        .routes(routes!(reading::read_page, markdown::write_page))
        .routes(routes!(recovery::get_page_recovery))
        .routes(routes!(recovery::recover_page))
        .routes(routes!(backlinks::list_page_backlinks))
        .routes(routes!(versions::list_versions))
        .routes(routes!(versions::get_version))
        .routes(routes!(versions::read_version))
        .routes(routes!(versions::get_version_changes))
        .routes(routes!(versions::rename_version))
        .routes(routes!(restoring::restore_version))
}
