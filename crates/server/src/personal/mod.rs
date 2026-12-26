//! What a member keeps for themselves.

mod favorites;
mod visits;

use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::AppState;

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(favorites::favorites))
        .routes(routes!(favorites::set_favorite, favorites::remove_favorite))
        .routes(routes!(visits::recent))
        .routes(routes!(visits::record_visit))
}
