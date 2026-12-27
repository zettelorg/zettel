//! Imports from Trilium: the archive comes in, is analysed, and becomes pages once somebody starts it.
//!
//! ```text
//! upload.rs ──▶ listing.rs ──▶ reading.rs ──▶ (somebody reads the report) ──▶ pages.rs ──▶ files.rs
//!                                  └─────────────── whole.rs ────────────────────┘
//! ```
//!
//! The parser is in `zettel-import`, and all SQL in `zettel_db::imports`. `steps.rs` drives the two, a step at a time,
//! and `run.rs` sees to it that every import has its turn. `session.rs` is an export while it is open, `memory.rs`
//! where the memory for that comes from, and `reader.rs` lets the parser read the archive where it is stored.
//!
//! `whole.rs` makes the pages of a note, for the analysis as well: so the report says what will be lost, and not what
//! might be. It has the blocks from `blocks/`, and `parts.rs` divides what is too much for one page.
//!
//! What is in an export is nobody's business but its owner's. Neither a title nor the name of a file goes to the
//! log.

mod archive;
mod blocks;
mod care;
mod copies;
mod files;
mod labels;
mod listing;
mod memory;
mod pages;
mod parts;
mod reader;
mod reading;
mod routes;
mod run;
mod session;
mod steps;
mod tally;
#[cfg(test)]
mod testing;
mod upload;
mod whole;

pub use run::run_imports;

use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::AppState;

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(routes::list_imports, upload::upload_import))
        .routes(routes!(routes::get_import, routes::cancel_import))
        .routes(routes!(routes::list_import_items))
        .routes(routes!(routes::start_import))
        .routes(routes!(routes::delete_import_record))
}
