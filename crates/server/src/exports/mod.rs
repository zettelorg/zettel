//! A workspace, a space, or a page with what is below it, as one ZIP for whoever asks.
//!
//! It has what its reader can open, by the queries that show them the tree and a page everywhere else: there is
//! no rule of its own here about who reads what. `zettel-export` makes the archive and knows neither the database
//! nor who asks; this reads the pages one after the other and gives out the bytes while they are made.

mod download;
mod last;
mod page;
mod room;
mod stream;
#[cfg(test)]
pub(crate) mod testing;
mod threads;
mod tree;

use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

pub(crate) use room::CONNECTIONS;
pub use room::Exports;

use crate::AppState;

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(download::download_workspace_export))
        .routes(routes!(download::download_space_export))
        .routes(routes!(download::download_page_export))
        .routes(routes!(last::get_export_state))
}
