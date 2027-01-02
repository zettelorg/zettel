//! Public links: pages that anybody with the address can read.
//!
//! `manage.rs` and `workspace.rs` are for members, and `address.rs` makes and opens the addresses. `read.rs` is for visitors, and the only place that takes a
//! [`Visiting`](visitor::Visiting): somebody who has shown the secret of a link, and nothing else. They ask for no
//! cookie and no token, and answer everybody alike.

pub(crate) mod address;
mod answer;
mod due;
mod manage;
mod read;
mod text;
mod values;
mod visitor;
mod workspace;

pub(crate) use address::Addresses;
pub(crate) use answer::Unread;
pub use due::run_public_links;

use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::AppState;

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(
            manage::list_page_public_links,
            manage::create_public_link,
            manage::revoke_page_public_links
        ))
        .routes(routes!(
            manage::change_public_link,
            manage::revoke_public_link
        ))
        .routes(routes!(manage::renew_public_link))
        .routes(routes!(manage::read_public_link_address))
        .routes(routes!(manage::take_public_link))
        .routes(routes!(
            workspace::list_public_links,
            workspace::set_public_links
        ))
        .routes(routes!(workspace::end_public_link))
        .routes(routes!(read::open_public_link))
        .routes(routes!(read::get_public_page))
        .routes(routes!(read::list_public_pages))
        .routes(routes!(read::list_public_rows))
        .routes(routes!(read::download_public_file))
}
