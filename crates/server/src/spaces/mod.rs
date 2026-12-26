//! Spaces, and who can open them.

mod access;
mod manage;

use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

pub(crate) use self::manage::SpacePath;

use crate::AppState;

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(manage::list_spaces, manage::create_space))
        .routes(routes!(manage::change_space, manage::delete_space))
        .routes(routes!(access::get_space_access, access::set_space_access))
}
