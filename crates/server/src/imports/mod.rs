//! Imports: the archive that some program has exported comes in, is analysed, and becomes pages once somebody starts it.
//!
//! ```text
//! upload.rs ──▶ steps.rs ──▶ reading.rs ──▶ (somebody reads the report) ──▶ pages.rs ──▶ files.rs
//!                                  └─────────────── whole.rs ────────────────────┘
//! ```
//!
//! Which program it is, only `source.rs` and the folders `trilium/`, `zettel/`, `notes/` and `notion/` know, one for each. All else is one
//! engine: it asks the [`Source`](source::Source) for its list, its texts and its files. The server finds out by itself
//! which one an archive is from.
//!
//! The parsers are in `zettel-import`, and all SQL in `zettel_db::imports`. `steps.rs` drives the two, a step at a time,
//! and `run.rs` sees to it that every import has its turn. `session.rs` is an export while it is open, `memory.rs`
//! where the memory for that comes from, and `reader.rs` lets the parser read the archive where it is stored.
//!
//! `whole.rs` makes the pages of a note, for the analysis as well: so the report says what will be lost, and not what
//! might be. It has the blocks from the program's folder, and `blocks/` makes those of a text that a parser has read, and `parts.rs` divides what is too much for one page.
//!
//! What is in an export is nobody's business but its owner's. Neither a title nor the name of a file goes to the
//! log.

mod archive;
mod blocks;
mod care;
mod files;
mod foreign;
mod formulas;
mod labels;
mod marks;
mod memory;
mod notes;
mod notion;
mod pages;
mod parts;
mod reader;
mod reading;
mod routes;
mod run;
mod session;
mod source;
mod steps;
mod tally;
#[cfg(test)]
mod testing;
mod trilium;
mod types;
mod upload;
mod whole;
mod zettel;

pub use run::run_imports;

use axum::extract::DefaultBodyLimit;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::AppState;

/// The names of 5,000 tags, with the longest letters in all of them. Any other request here has far less.
const START_LIMIT: usize = 4 << 20;

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    let start = OpenApiRouter::new().routes(routes!(routes::start_import));
    let start = start.layer(DefaultBodyLimit::max(START_LIMIT));
    OpenApiRouter::new()
        .routes(routes!(routes::list_imports, upload::upload_import))
        .routes(routes!(routes::get_import, routes::cancel_import))
        .routes(routes!(routes::list_import_items))
        .merge(start)
        .routes(routes!(routes::delete_import_record))
}
