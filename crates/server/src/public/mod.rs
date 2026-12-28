//! Public links: pages that anybody with the address can read.
//!
//! `manage.rs` and `workspace.rs` are for members. `read.rs` is for visitors, and the only place that takes a
//! [`Visiting`](visitor::Visiting): somebody who has shown the secret of a link, and nothing else. They ask for no
//! cookie and no token, and answer everybody alike.

mod answer;
mod manage;
mod read;
mod text;
mod visitor;
mod workspace;

pub(crate) use answer::Unread;

use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::AppState;

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(
            manage::get_public_link,
            manage::create_public_link,
            manage::change_public_link,
            manage::revoke_public_link
        ))
        .routes(routes!(manage::renew_public_link))
        .routes(routes!(
            workspace::list_public_links,
            workspace::set_public_links
        ))
        .routes(routes!(read::open_public_link))
        .routes(routes!(read::get_public_page))
        .routes(routes!(read::list_public_pages))
        .routes(routes!(read::download_public_file))
}
