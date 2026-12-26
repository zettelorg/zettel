//! Searching, and the index for it.

use axum::http::StatusCode;
use serde_json::json;

use super::world::Caller;
use super::{Case, in_workspace, no_body, no_query};

/// The routes here whose handler is a stub.
pub(super) const NOT_BUILT: &[&str] = &[
    "POST /api/workspaces/{workspace_id}/search",
    "GET /api/workspaces/{workspace_id}/search/state",
    "POST /api/workspaces/{workspace_id}/search/rebuild",
];

pub(super) fn cases() -> Vec<Case> {
    vec![
        Case {
            op: "POST /api/workspaces/{workspace_id}/search",
            path: in_workspace,
            query: no_query,
            // The guest reads `extended`, which has this tag and is called "Notes for Gus".
            body: |w| {
                json!({
                    "text": "notes",
                    "typing": "complete",
                    "filters": [{ "filter": "tag", "tag_id": w.tags.read_me }],
                    "sort": "best",
                    "after": null,
                })
            },
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/search/state",
            path: in_workspace,
            query: no_query,
            body: no_body,
            caller: Caller::Admin,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/search/rebuild",
            path: in_workspace,
            query: no_query,
            body: no_body,
            caller: Caller::Admin,
            success: StatusCode::ACCEPTED,
        },
    ]
}
