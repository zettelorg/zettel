//! What is on a page: its blocks, as they are read, written and edited together.

use axum::http::StatusCode;
use serde_json::json;

use super::world::{Caller, World};
use super::{Case, after_the_start, no_body, no_query};

/// The routes here whose handler is a stub.
pub(super) const NOT_BUILT: &[&str] = &[
    "GET /api/workspaces/{workspace_id}/pages/{page_id}/body",
    "PUT /api/workspaces/{workspace_id}/pages/{page_id}/body",
    "GET /api/workspaces/{workspace_id}/pages/{page_id}/markdown",
    "PUT /api/workspaces/{workspace_id}/pages/{page_id}/markdown",
    "GET /api/workspaces/{workspace_id}/pages/{page_id}/recovery",
    "POST /api/workspaces/{workspace_id}/pages/{page_id}/body/recover",
    "GET /api/workspaces/{workspace_id}/pages/{page_id}/backlinks",
];

pub(super) fn on_page(world: &World, page: zettel_api::PageId) -> Vec<(&'static str, String)> {
    vec![
        ("workspace_id", world.a.id.0.to_string()),
        ("page_id", page.0.to_string()),
    ]
}

/// A page that everybody in the workspace can read.
pub(super) fn read_by_all(world: &World) -> Vec<(&'static str, String)> {
    on_page(world, world.pages.extended)
}

/// A page that everybody but the guest can edit.
pub(super) fn edited_by_members(world: &World) -> Vec<(&'static str, String)> {
    on_page(world, world.pages.child)
}

fn damaged(world: &World) -> Vec<(&'static str, String)> {
    on_page(world, world.bodies.damaged)
}

pub(super) fn cases() -> Vec<Case> {
    vec![
        Case {
            op: "GET /api/workspaces/{workspace_id}/pages/{page_id}/socket",
            path: read_by_all,
            query: no_query,
            body: no_body,
            caller: Caller::Guest,
            // Without what a WebSocket is opened with, it gets no further than this.
            success: StatusCode::UPGRADE_REQUIRED,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/pages/{page_id}/body",
            path: read_by_all,
            query: no_query,
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "PUT /api/workspaces/{workspace_id}/pages/{page_id}/body",
            path: edited_by_members,
            query: no_query,
            body: |_| {
                let content = json!({ "type": "divider" });
                let block = json!({ "id": null, "indent": 0, "content": content });
                json!({ "mode": "append", "blocks": [block] })
            },
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/pages/{page_id}/markdown",
            path: read_by_all,
            query: no_query,
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "PUT /api/workspaces/{workspace_id}/pages/{page_id}/markdown",
            path: edited_by_members,
            query: no_query,
            body: |_| json!({ "mode": "append", "markdown": "- Milk" }),
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/pages/{page_id}/recovery",
            path: damaged,
            query: no_query,
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/{page_id}/body/recover",
            path: damaged,
            query: no_query,
            body: |_| json!({ "from": null }),
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/pages/{page_id}/backlinks",
            path: read_by_all,
            query: after_the_start,
            body: no_body,
            // `child` links to it, and the guest cannot see that page: theirs would be an empty list.
            caller: Caller::Member,
            success: StatusCode::OK,
        },
    ]
}
