//! Workspaces, the people in them, and what they do there.

mod audit;
mod groups;
mod invite_links;
pub(crate) mod invites;
mod members;
mod tokens;
mod workspaces;

use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::AppState;

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(workspaces::create_workspace))
        .routes(routes!(
            workspaces::workspace,
            workspaces::rename_workspace,
            workspaces::delete_workspace
        ))
        .routes(routes!(members::members))
        .routes(routes!(members::change_role, members::remove_member))
        .routes(routes!(groups::groups, groups::create_group))
        .routes(routes!(groups::rename_group, groups::delete_group))
        .routes(routes!(
            groups::add_group_member,
            groups::remove_group_member
        ))
        .routes(routes!(invites::invites, invites::create_invite))
        .routes(routes!(invites::revoke_invite))
        .routes(routes!(invites::renew_invite_link))
        .routes(routes!(invite_links::preview_invite))
        .routes(routes!(invite_links::accept_invite))
        .routes(routes!(tokens::api_tokens, tokens::create_api_token))
        .routes(routes!(tokens::revoke_api_token))
        .routes(routes!(audit::audit))
}
