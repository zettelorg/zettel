//! What a person was told in a workspace, and how much of it they have not read.

use axum::http::StatusCode;
use serde_json::json;

use super::world::{Caller, World};
use super::{Case, in_workspace, no_body, no_params, no_query};

/// What whoever owns both workspaces was told of `child`. They can open every page, so when one of theirs is not
/// there, it is because of the workspace, or because of the space that a token is for.
fn told(world: &World) -> String {
    world.told.of(world.pages.child).0.to_string()
}

fn one(world: &World) -> Vec<(&'static str, String)> {
    let mut path = in_workspace(world);
    path.push(("notification_id", told(world)));
    path
}

pub(super) fn cases() -> Vec<Case> {
    vec![
        Case {
            op: "GET /api/workspaces/{workspace_id}/notifications",
            path: in_workspace,
            query: |_| {
                "?after=ffffffff-ffff-7fff-bfff-ffffffffffff&limit=20&state=unread".to_owned()
            },
            body: no_body,
            caller: Caller::Both,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/notifications/count",
            path: in_workspace,
            query: no_query,
            body: no_body,
            caller: Caller::Both,
            success: StatusCode::OK,
        },
        Case {
            op: "PUT /api/workspaces/{workspace_id}/notifications/{notification_id}/state",
            path: one,
            query: no_query,
            body: |_| json!({ "state": "read" }),
            caller: Caller::Both,
            success: StatusCode::OK,
        },
        Case {
            op: "PUT /api/workspaces/{workspace_id}/notifications/read",
            path: in_workspace,
            query: no_query,
            // The newest of theirs. The two before it are of pages outside the space `team`.
            body: |world| json!({ "through": told(world) }),
            caller: Caller::Both,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/me/unread",
            path: no_params,
            query: no_query,
            body: no_body,
            caller: Caller::Both,
            success: StatusCode::OK,
        },
    ]
}
