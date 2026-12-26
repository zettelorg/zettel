//! Workspaces, the people in them, and what they do there.

mod audit;
mod groups;
mod invite_links;
mod invites;
mod members;
mod tokens;
mod workspaces;

use axum::Router;
use axum::routing::{delete, get, patch, post, put};
use utoipa::OpenApi;

use crate::AppState;

#[derive(Debug, OpenApi)]
#[openapi(paths(
    workspaces::create_workspace,
    workspaces::workspace,
    workspaces::rename_workspace,
    workspaces::delete_workspace,
    members::members,
    members::change_role,
    members::remove_member,
    groups::groups,
    groups::create_group,
    groups::rename_group,
    groups::delete_group,
    groups::add_group_member,
    groups::remove_group_member,
    invites::invites,
    invites::create_invite,
    invites::revoke_invite,
    invites::renew_invite_link,
    invite_links::preview_invite,
    invite_links::accept_invite,
    tokens::api_tokens,
    tokens::create_api_token,
    tokens::revoke_api_token,
    audit::audit,
))]
pub(crate) struct Doc;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/workspaces", post(workspaces::create_workspace))
        .route(
            "/workspaces/{workspace_id}",
            get(workspaces::workspace)
                .patch(workspaces::rename_workspace)
                .delete(workspaces::delete_workspace),
        )
        .route("/workspaces/{workspace_id}/members", get(members::members))
        .route(
            "/workspaces/{workspace_id}/members/{user_id}",
            patch(members::change_role).delete(members::remove_member),
        )
        .route(
            "/workspaces/{workspace_id}/groups",
            get(groups::groups).post(groups::create_group),
        )
        .route(
            "/workspaces/{workspace_id}/groups/{group_id}",
            patch(groups::rename_group).delete(groups::delete_group),
        )
        .route(
            "/workspaces/{workspace_id}/groups/{group_id}/members/{user_id}",
            put(groups::add_group_member).delete(groups::remove_group_member),
        )
        .route(
            "/workspaces/{workspace_id}/invites",
            get(invites::invites).post(invites::create_invite),
        )
        .route(
            "/workspaces/{workspace_id}/invites/{invite_id}",
            delete(invites::revoke_invite),
        )
        .route(
            "/workspaces/{workspace_id}/invites/{invite_id}/link",
            post(invites::renew_invite_link),
        )
        .route("/auth/invites/preview", post(invite_links::preview_invite))
        .route("/auth/invites/accept", post(invite_links::accept_invite))
        .route(
            "/workspaces/{workspace_id}/tokens",
            get(tokens::api_tokens).post(tokens::create_api_token),
        )
        .route(
            "/workspaces/{workspace_id}/tokens/{token_id}",
            delete(tokens::revoke_api_token),
        )
        .route("/workspaces/{workspace_id}/audit", get(audit::audit))
}
