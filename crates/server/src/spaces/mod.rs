//! Spaces, and who can open them.

mod access;
mod manage;

use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::AppState;

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(manage::spaces, manage::create_space))
        .routes(routes!(manage::edit_space, manage::delete_space))
        .routes(routes!(access::space_access, access::set_space_access))
}
