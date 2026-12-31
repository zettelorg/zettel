//! Searching, and the index for it.

use axum::http::StatusCode;
use serde_json::json;

use super::world::Caller;
use super::{Case, in_workspace, no_body, no_query};

pub(super) fn cases() -> Vec<Case> {
    vec![
        Case {
            op: "POST /api/workspaces/{workspace_id}/search",
            path: in_workspace,
            query: no_query,
            // The guest reads `extended`, which has this tag and is called "Notes for Gus". The owner has made it, whom a
            // program names by their id: it says a tag by its name, which both workspaces have.
            body: |w| {
                json!({
                    "text": "notes",
                    "typing": "complete",
                    "tag_ids": [w.tags.read_me],
                    "created_by_ids": [w.a.owner.id],
                    "edited_from": "2020-01-01",
                    "sort": "best",
                    "limit": 5,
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
