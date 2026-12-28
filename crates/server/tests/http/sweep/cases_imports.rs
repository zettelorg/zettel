//! Imports from Trilium.

use axum::http::StatusCode;
use serde_json::json;

use super::world::{Caller, World};
use super::{Case, in_workspace, no_body, no_query};

/// The routes here whose handler is a stub.
pub(super) const NOT_BUILT: &[&str] = &[];

/// One of the member that waits to be started. Admins see it as well.
fn ready(world: &World) -> Vec<(&'static str, String)> {
    let mut path = in_workspace(world);
    path.push(("import_id", world.imports.ready.0.to_string()));
    path
}

/// One of the owner that is over.
fn done(world: &World) -> Vec<(&'static str, String)> {
    let mut path = in_workspace(world);
    path.push(("import_id", world.imports.done.0.to_string()));
    path
}

pub(super) fn cases() -> Vec<Case> {
    vec![
        Case {
            op: "GET /api/workspaces/{workspace_id}/imports",
            path: in_workspace,
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/imports",
            path: in_workspace,
            query: |_| "?name=notes.zip".to_owned(),
            body: |_| json!("PK, and the bytes of a ZIP"),
            // The member has one already that waits.
            caller: Caller::Owner,
            success: StatusCode::CREATED,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/imports/{import_id}",
            path: ready,
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "DELETE /api/workspaces/{workspace_id}/imports/{import_id}",
            path: ready,
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "DELETE /api/workspaces/{workspace_id}/imports/{import_id}/record",
            path: done,
            query: no_query,
            body: no_body,
            caller: Caller::Owner,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/imports/{import_id}/items",
            path: ready,
            query: |_| "?state=pending&warning=damaged_content&after=0".to_owned(),
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/imports/{import_id}/start",
            path: ready,
            query: |_| "?public=accept".to_owned(),
            body: |w| {
                json!({
                    "parent": { "in": "page", "page_id": w.pages.child },
                    "tags": ["weather"],
                    "unlinked_attachments": "append",
                })
            },
            caller: Caller::Member,
            success: StatusCode::OK,
        },
    ]
}
