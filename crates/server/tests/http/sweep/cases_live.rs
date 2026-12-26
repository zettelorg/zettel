//! Favourites, recent pages and the event socket.

use axum::http::StatusCode;
use serde_json::json;

use super::world::Caller;
use super::{Area, Case, in_workspace, no_body, no_query};

/// Routes whose handler is still a stub. The sweep fails on one that answers, so the list can only
/// get shorter.
const NOT_BUILT: &[&str] = &[
    "GET /api/workspaces/{workspace_id}/favorites",
    "PUT /api/workspaces/{workspace_id}/pages/{page_id}/favorite",
    "DELETE /api/workspaces/{workspace_id}/pages/{page_id}/favorite",
    "PUT /api/workspaces/{workspace_id}/pages/{page_id}/visit",
    "GET /api/workspaces/{workspace_id}/recent",
    "GET /api/workspaces/{workspace_id}/events",
];

pub(super) fn area() -> Area {
    Area {
        cases: cases(),
        not_built: NOT_BUILT,
    }
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            op: "GET /api/workspaces/{workspace_id}/favorites",
            path: in_workspace,
            query: no_query,
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "PUT /api/workspaces/{workspace_id}/pages/{page_id}/favorite",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("page_id", w.pages.extended.0.to_string()),
                ]
            },
            query: no_query,
            body: |_| json!({ "order": { "to": "last" } }),
            caller: Caller::Guest,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "DELETE /api/workspaces/{workspace_id}/pages/{page_id}/favorite",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("page_id", w.pages.extended.0.to_string()),
                ]
            },
            query: no_query,
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "PUT /api/workspaces/{workspace_id}/pages/{page_id}/visit",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("page_id", w.pages.extended.0.to_string()),
                ]
            },
            query: no_query,
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/recent",
            path: in_workspace,
            query: no_query,
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            // `oneshot` cannot upgrade. axum answers this only once every extractor has let the call pass.
            op: "GET /api/workspaces/{workspace_id}/events",
            path: in_workspace,
            query: no_query,
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::UPGRADE_REQUIRED,
        },
    ]
}
