//! Workspaces, the people in them, and what they do there.

mod all;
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
        .routes(routes!(all::list_all_workspaces))
        .routes(routes!(all::delete_any_workspace))
        .routes(routes!(workspaces::create_workspace))
        .routes(routes!(
            workspaces::get_workspace,
            workspaces::rename_workspace,
            workspaces::delete_workspace
        ))
        .routes(routes!(members::list_members))
        .routes(routes!(members::change_member_role, members::remove_member))
        .routes(routes!(groups::list_groups, groups::create_group))
        .routes(routes!(groups::rename_group, groups::delete_group))
        .routes(routes!(
            groups::add_group_member,
            groups::remove_group_member
        ))
        .routes(routes!(invites::list_invites, invites::create_invite))
        .routes(routes!(invites::revoke_invite))
        .routes(routes!(invites::renew_invite_link))
        .routes(routes!(invite_links::preview_invite))
        .routes(routes!(invite_links::accept_invite))
        .routes(routes!(tokens::list_tokens, tokens::create_token))
        .routes(routes!(tokens::revoke_token))
        .routes(routes!(tokens::get_token))
        .routes(routes!(audit::list_audit))
}
