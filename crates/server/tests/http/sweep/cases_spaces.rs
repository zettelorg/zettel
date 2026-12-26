//! Spaces, and who can open spaces and pages.

use axum::http::StatusCode;
use serde_json::json;

use super::world::Caller;
use super::{Area, Case, in_workspace, no_body, no_query};

/// Routes whose handler is still a stub. The sweep fails on one that answers, so the list can only
/// get shorter.
const NOT_BUILT: &[&str] = &[
    "GET /api/workspaces/{workspace_id}/spaces",
    "POST /api/workspaces/{workspace_id}/spaces",
    "PATCH /api/workspaces/{workspace_id}/spaces/{space_id}",
    "DELETE /api/workspaces/{workspace_id}/spaces/{space_id}",
    "GET /api/workspaces/{workspace_id}/spaces/{space_id}/access",
    "PUT /api/workspaces/{workspace_id}/spaces/{space_id}/access",
    "GET /api/workspaces/{workspace_id}/pages/{page_id}/access",
    "PUT /api/workspaces/{workspace_id}/pages/{page_id}/access",
    "POST /api/workspaces/{workspace_id}/pages/{page_id}/access/restrict",
    "POST /api/workspaces/{workspace_id}/pages/{page_id}/access/inherit",
    "GET /api/workspaces/{workspace_id}/pages/{page_id}/guest-invites",
    "POST /api/workspaces/{workspace_id}/pages/{page_id}/guest-invites",
    "DELETE /api/workspaces/{workspace_id}/pages/{page_id}/guest-invites/{invite_id}",
    "POST /api/workspaces/{workspace_id}/pages/{page_id}/guest-invites/{invite_id}/link",
    "GET /api/workspaces/{workspace_id}/orphans",
    "POST /api/workspaces/{workspace_id}/orphans/{access_list_id}/takeover",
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
            op: "GET /api/workspaces/{workspace_id}/spaces",
            path: in_workspace,
            query: no_query,
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/spaces",
            path: in_workspace,
            query: no_query,
            body: |_| json!({ "name": "Kitchen", "icon": null, "everyone": "edit" }),
            caller: Caller::Admin,
            success: StatusCode::CREATED,
        },
        Case {
            op: "PATCH /api/workspaces/{workspace_id}/spaces/{space_id}",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("space_id", w.pages.team.id.0.to_string()),
                ]
            },
            query: no_query,
            body: |_| json!({ "edit": "rename", "name": "Family" }),
            caller: Caller::Owner,
            success: StatusCode::OK,
        },
        Case {
            op: "DELETE /api/workspaces/{workspace_id}/spaces/{space_id}",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("space_id", w.pages.empty.id.0.to_string()),
                ]
            },
            query: no_query,
            body: no_body,
            caller: Caller::Owner,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/spaces/{space_id}/access",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("space_id", w.pages.team.id.0.to_string()),
                ]
            },
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "PUT /api/workspaces/{workspace_id}/spaces/{space_id}/access",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("space_id", w.pages.team.id.0.to_string()),
                ]
            },
            query: no_query,
            body: |w| json!({ "grantee": { "kind": "user", "user_id": w.a.guest.id }, "change": { "change": "set", "level": "view" } }),
            caller: Caller::Owner,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/pages/{page_id}/access",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("page_id", w.pages.root.0.to_string()),
                ]
            },
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "PUT /api/workspaces/{workspace_id}/pages/{page_id}/access",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("page_id", w.pages.root.0.to_string()),
                ]
            },
            query: no_query,
            body: |w| json!({ "grantee": { "kind": "user", "user_id": w.a.guest.id }, "change": { "change": "set", "level": "view" } }),
            caller: Caller::Owner,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/{page_id}/access/restrict",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("page_id", w.pages.root.0.to_string()),
                ]
            },
            query: no_query,
            body: |_| json!({ "keep": "only_me" }),
            caller: Caller::Owner,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/{page_id}/access/inherit",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("page_id", w.pages.extended.0.to_string()),
                ]
            },
            query: no_query,
            body: no_body,
            caller: Caller::Owner,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/pages/{page_id}/guest-invites",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("page_id", w.pages.restricted.0.to_string()),
                ]
            },
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/{page_id}/guest-invites",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("page_id", w.pages.restricted.0.to_string()),
                ]
            },
            query: no_query,
            body: |_| json!({ "level": "view", "label": "Gus", "lifetime": "week" }),
            caller: Caller::Member,
            success: StatusCode::CREATED,
        },
        Case {
            op: "DELETE /api/workspaces/{workspace_id}/pages/{page_id}/guest-invites/{invite_id}",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("page_id", w.pages.restricted.0.to_string()),
                    ("invite_id", w.pages.page_invite.0.to_string()),
                ]
            },
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/{page_id}/guest-invites/{invite_id}/link",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("page_id", w.pages.restricted.0.to_string()),
                    ("invite_id", w.pages.page_invite.0.to_string()),
                ]
            },
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/orphans",
            path: in_workspace,
            query: no_query,
            body: no_body,
            caller: Caller::Admin,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/orphans/{access_list_id}/takeover",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("access_list_id", w.pages.orphaned_list.0.to_string()),
                ]
            },
            query: no_query,
            body: |_| json!({ "reason": "Nobody is left on it" }),
            caller: Caller::Admin,
            success: StatusCode::NO_CONTENT,
        },
    ]
}
