//! The older versions of a page.

use axum::http::StatusCode;
use serde_json::json;

use super::cases_bodies::edited_by_members;
use super::world::{Caller, World};
use super::{Case, no_body, no_query};

fn older(world: &World) -> Vec<(&'static str, String)> {
    let mut path = edited_by_members(world);
    path.push(("version_id", world.version.0.to_string()));
    path
}

pub(super) fn cases() -> Vec<Case> {
    vec![
        Case {
            op: "GET /api/workspaces/{workspace_id}/pages/{page_id}/versions",
            path: edited_by_members,
            // Before the last entry that there can be.
            query: |_| format!("?after={}{}&limit=20", "7fffffffffffffff", "0".repeat(32)),
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/pages/{page_id}/versions/{version_id}",
            path: older,
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/pages/{page_id}/versions/{version_id}/markdown",
            path: older,
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/pages/{page_id}/versions/{version_id}/changes",
            path: older,
            query: |_| "?with=now".to_owned(),
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "PUT /api/workspaces/{workspace_id}/pages/{page_id}/versions/{version_id}/name",
            path: older,
            query: no_query,
            body: |_| json!({ "name": "The first draft" }),
            caller: Caller::Member,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/{page_id}/versions/{version_id}/restore",
            path: older,
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::OK,
        },
    ]
}
