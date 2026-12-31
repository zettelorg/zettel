//! The tree, single pages and the trash.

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
            op: "POST /api/workspaces/{workspace_id}/pages",
            path: in_workspace,
            query: no_query,
            // A file is in the same commit as its page. Those of a page that is there are commits of their own: see
            // `files/with_a_text.rs`.
            body: |w| {
                let file = json!({ "content": "aGkh", "name": "notes.txt" });
                json!({
                    "parent_page_id": w.pages.root, "title": "New", "markdown": "[Notes](file:0)", "files": [file],
                })
            },
            caller: Caller::Member,
            success: StatusCode::CREATED,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/pages/{page_id}",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("page_id", w.pages.extended.0.to_string()),
                ]
            },
            query: no_query,
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "PATCH /api/workspaces/{workspace_id}/pages/{page_id}",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("page_id", w.pages.child.0.to_string()),
                ]
            },
            query: no_query,
            body: |_| {
                json!({
                    "title": "Money", "icon": "\u{1f4b0}", "other_names": ["Costs"], "expected_titles": ["Budget"],
                    "expected_icon": "", "expected_other_names": [],
                })
            },
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/{page_id}/move",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("page_id", w.pages.child.0.to_string()),
                ]
            },
            query: |_| "?public=accept".to_owned(),
            body: |w| json!({ "space_id": w.pages.team.id, "position": "first", "access_change": "ask" }),
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/{page_id}/duplicate",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("page_id", w.pages.child.0.to_string()),
                ]
            },
            query: no_query,
            body: |_| json!({ "subpages": "all" }),
            caller: Caller::Member,
            success: StatusCode::CREATED,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/{page_id}/trash",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("page_id", w.pages.child.0.to_string()),
                ]
            },
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/{page_id}/restore",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("page_id", w.pages.trashed.0.to_string()),
                ]
            },
            query: |_| "?public=accept".to_owned(),
            body: |_| json!({}),
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "DELETE /api/workspaces/{workspace_id}/pages/{page_id}",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("page_id", w.pages.trashed.0.to_string()),
                ]
            },
            query: no_query,
            body: no_body,
            caller: Caller::Owner,
            success: StatusCode::NO_CONTENT,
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
            body: |w| {
                json!({
                    "page_ids": [w.pages.extended, w.pages.child],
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

/// Moves and restores that let other people read the page, and agree to it. Beside the cases above,
/// which change nobody's access.
pub(super) fn consenting() -> Vec<Case> {
    vec![
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/{page_id}/move",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("page_id", w.pages.child.0.to_string()),
                ]
            },
            query: |_| "?public=accept".to_owned(),
            body: |w| json!({ "space_id": w.pages.closed.id }),
            caller: Caller::Owner,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/{page_id}/restore",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("page_id", w.pages.trashed.0.to_string()),
                ]
            },
            query: |_| "?public=accept".to_owned(),
            body: |w| json!({ "space_id": w.pages.closed.id }),
            caller: Caller::Owner,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/move",
            path: in_workspace,
            query: |_| "?public=accept".to_owned(),
            body: |w| json!({ "page_ids": [w.pages.child], "space_id": w.pages.closed.id }),
            caller: Caller::Owner,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/restore",
            path: in_workspace,
            query: |_| "?public=accept".to_owned(),
            body: |w| json!({ "page_ids": [w.pages.trashed], "space_id": w.pages.closed.id }),
            caller: Caller::Owner,
            success: StatusCode::OK,
        },
    ]
}
