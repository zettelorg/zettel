//! Imports from Trilium: the archive comes in, is analysed, and becomes pages once somebody starts it.

mod routes;
mod upload;

use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::AppState;

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(routes::list_imports, upload::upload_import))
        .routes(routes!(routes::get_import, routes::cancel_import))
        .routes(routes!(routes::list_import_items))
        .routes(routes!(routes::start_import))
}
