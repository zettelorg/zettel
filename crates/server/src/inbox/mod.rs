//! What a person was told in a workspace, and how much of it they have not read.
//!
//! Everything here is about the caller alone, and of pages that they can open now. A program reads the inbox
//! of whoever made its token, and one for a single space only what is about pages there. The assistant of the
//! server gets nothing of it, and a visitor with a public link has no route to it.

mod everywhere;
mod telling;
mod told;

use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::AppState;

pub use telling::tell_of_mentions;

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(told::list_notifications))
        .routes(routes!(told::get_notification_count))
        .routes(routes!(told::set_notification_state))
        .routes(routes!(told::set_notifications_read))
        .routes(routes!(everywhere::list_unread_workspaces))
}
