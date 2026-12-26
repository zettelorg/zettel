//! The files of pages. Whoever sends or reads one may be slow, so nothing here holds a connection to the
//! database while it waits for them.

mod add;
mod name;
mod range;
mod read;
mod serve;

use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use zettel_api::UserId;

use crate::AppState;
use crate::http::lines::{Lines, Places};

/// How many files are taken in at the same time. Each needs about a megabyte of memory. Whoever sends more
/// waits, and makes nobody else wait.
const UPLOADS: Places = Places {
    in_all: 64,
    for_each: 3,
};

/// What the uploads of a server share. Clones share it.
#[derive(Debug, Clone)]
pub struct Files {
    uploads: Lines<UserId>,
}

impl Default for Files {
    fn default() -> Self {
        Self {
            uploads: Lines::new(UPLOADS),
        }
    }
}

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(read::list_files, add::upload_file))
        .routes(routes!(add::copy_files))
        .routes(routes!(read::download_file))
}
