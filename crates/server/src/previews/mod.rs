//! Previews of links. Somebody who edits a page asks for one, the server fetches it when it gets to it (`worker.rs`), and
//! everybody who reads the page sees what it has found.
//!
//! Only a person at a browser can ask. What a program reads, an AI client above all, may tell it to send what it knows
//! somewhere, and an address is enough to do that. A preview is nothing that a program needs. A file is: `files/fetch.rs`
//! has the server get one for whoever may write, a program too, by the same rules for where it goes.

mod config;
mod routes;
mod worker;

use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::AppState;

pub use config::LinkPreviews;
pub(crate) use config::{read as read_config, tell};
pub use worker::run_previews;

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(routes::list_previews, routes::fetch_preview))
        .routes(routes!(routes::get_preview_use))
}
