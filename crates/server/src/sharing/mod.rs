//! Who can open a page.

mod access;
mod guest_invites;
mod orphans;

use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::AppState;

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(access::get_page_access, access::set_page_access))
        .routes(routes!(access::restrict_page))
        .routes(routes!(access::inherit_page_access))
        .routes(routes!(
            guest_invites::list_guest_invites,
            guest_invites::create_guest_invite
        ))
        .routes(routes!(guest_invites::revoke_guest_invite))
        .routes(routes!(guest_invites::renew_guest_invite_link))
        .routes(routes!(orphans::list_orphans))
        .routes(routes!(orphans::take_over_orphan))
}
