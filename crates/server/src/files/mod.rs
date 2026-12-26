//! The files of pages. Whoever sends or reads one may be slow, so nothing here holds a connection to the
//! database while it waits for them.

mod add;
mod read;

use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::AppState;

/// What the uploads and downloads of a server share. Clones share it.
#[derive(Debug, Clone, Default)]
pub struct Files {}

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(read::list_files, add::upload_file))
        .routes(routes!(add::copy_files))
        .routes(routes!(read::download_file))
}
