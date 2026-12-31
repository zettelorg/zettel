//! The tree, the trash, and several pages at once.

use axum::http::StatusCode;
use serde_json::json;

use super::world::Caller;
use super::{Case, after_the_start, in_workspace, no_body, no_query};

pub(super) fn cases() -> Vec<Case> {
    vec![
        Case {
            op: "GET /api/workspaces/{workspace_id}/tree",
            path: in_workspace,
            query: after_the_start,
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/page-tree",
            path: in_workspace,
            // Behind a place before all others is the database below the page.
            query: |w| {
                let page = w.pages.extended.0;
                format!("?page_ids={page}&depth=1&limit=10&after=below_{page}_00")
            },
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/pages",
            path: in_workspace,
            query: |w| format!("?ids={}", w.pages.extended.0),
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/trash",
            path: in_workspace,
            query: no_query,
            body: |w| json!({ "page_ids": [w.pages.child, w.pages.extended] }),
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/move",
            path: in_workspace,
            query: |_| "?public=accept".to_owned(),
            // Not `extended`: a token for the space may change nothing there, wherever it goes. What becomes of several at
            // once is in `tests/http/pages`.
            body: |w| {
                json!({
                    "page_ids": [w.pages.child],
                    "space_id": w.pages.team.id,
                    "position": "first",
                    "access_change": "ask",
                })
            },
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/restore",
            path: in_workspace,
            query: |_| "?public=accept".to_owned(),
            body: |w| json!({ "page_ids": [w.pages.trashed] }),
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/trash",
            path: in_workspace,
            // After a moment in the year 2100.
            query: |_| {
                "?after=4102444800000000_00000000-0000-7000-8000-000000000000&limit=20".to_owned()
            },
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::OK,
        },
    ]
}
