//! Workspaces, members, groups, invites, API tokens and the audit log.

use axum::http::StatusCode;
use serde_json::json;

use super::world::Caller;
use super::{Area, Case, id_of, no_body, no_params, no_query};

/// Routes whose handler is still a stub. The sweep fails on one that answers, so the list can only
/// get shorter.
const NOT_BUILT: &[&str] = &[
    "POST /api/workspaces",
    "GET /api/workspaces/{workspace_id}",
    "PATCH /api/workspaces/{workspace_id}",
    "DELETE /api/workspaces/{workspace_id}",
    "GET /api/workspaces/{workspace_id}/members",
    "PATCH /api/workspaces/{workspace_id}/members/{user_id}",
    "DELETE /api/workspaces/{workspace_id}/members/{user_id}",
    "GET /api/workspaces/{workspace_id}/groups",
    "POST /api/workspaces/{workspace_id}/groups",
    "PATCH /api/workspaces/{workspace_id}/groups/{group_id}",
    "DELETE /api/workspaces/{workspace_id}/groups/{group_id}",
    "PUT /api/workspaces/{workspace_id}/groups/{group_id}/members/{user_id}",
    "DELETE /api/workspaces/{workspace_id}/groups/{group_id}/members/{user_id}",
    "GET /api/workspaces/{workspace_id}/invites",
    "POST /api/workspaces/{workspace_id}/invites",
    "DELETE /api/workspaces/{workspace_id}/invites/{invite_id}",
    "POST /api/workspaces/{workspace_id}/invites/{invite_id}/link",
    "POST /api/auth/invites/preview",
    "POST /api/auth/invites/accept",
    "GET /api/workspaces/{workspace_id}/tokens",
    "POST /api/workspaces/{workspace_id}/tokens",
    "DELETE /api/workspaces/{workspace_id}/tokens/{token_id}",
    "GET /api/workspaces/{workspace_id}/audit",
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
            op: "POST /api/workspaces",
            path: no_params,
            query: no_query,
            body: |_| json!({ "name": "Work", "slug": "work" }),
            caller: Caller::InstanceAdmin,
            success: StatusCode::CREATED,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}",
            path: |w| vec![("workspace_id", w.a.id.0.to_string())],
            query: no_query,
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "PATCH /api/workspaces/{workspace_id}",
            path: |w| vec![("workspace_id", w.a.id.0.to_string())],
            query: no_query,
            body: |_| json!({ "name": "Family" }),
            caller: Caller::Admin,
            success: StatusCode::OK,
        },
        Case {
            op: "DELETE /api/workspaces/{workspace_id}",
            path: |w| vec![("workspace_id", w.a.id.0.to_string())],
            query: |w| format!("?confirm={}", w.a.slug),
            body: no_body,
            caller: Caller::Owner,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/members",
            path: |w| vec![("workspace_id", w.a.id.0.to_string())],
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "PATCH /api/workspaces/{workspace_id}/members/{user_id}",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("user_id", id_of(&w.a.member)),
                ]
            },
            query: no_query,
            body: |_| json!({ "role": "admin" }),
            caller: Caller::Admin,
            success: StatusCode::OK,
        },
        Case {
            op: "DELETE /api/workspaces/{workspace_id}/members/{user_id}",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("user_id", id_of(&w.a.guest)),
                ]
            },
            query: no_query,
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/groups",
            path: |w| vec![("workspace_id", w.a.id.0.to_string())],
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/groups",
            path: |w| vec![("workspace_id", w.a.id.0.to_string())],
            query: no_query,
            body: |_| json!({ "name": "Parents" }),
            caller: Caller::Admin,
            success: StatusCode::CREATED,
        },
        Case {
            op: "PATCH /api/workspaces/{workspace_id}/groups/{group_id}",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("group_id", w.a.group.0.to_string()),
                ]
            },
            query: no_query,
            body: |_| json!({ "name": "Parents" }),
            caller: Caller::Admin,
            success: StatusCode::OK,
        },
        Case {
            op: "DELETE /api/workspaces/{workspace_id}/groups/{group_id}",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("group_id", w.a.group.0.to_string()),
                ]
            },
            query: no_query,
            body: no_body,
            caller: Caller::Admin,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "PUT /api/workspaces/{workspace_id}/groups/{group_id}/members/{user_id}",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("group_id", w.a.group.0.to_string()),
                    ("user_id", id_of(&w.a.member)),
                ]
            },
            query: no_query,
            body: no_body,
            caller: Caller::Admin,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "DELETE /api/workspaces/{workspace_id}/groups/{group_id}/members/{user_id}",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("group_id", w.a.group.0.to_string()),
                    ("user_id", id_of(&w.a.member)),
                ]
            },
            query: no_query,
            body: no_body,
            caller: Caller::Admin,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/invites",
            path: |w| vec![("workspace_id", w.a.id.0.to_string())],
            query: no_query,
            body: no_body,
            caller: Caller::Admin,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/invites",
            path: |w| vec![("workspace_id", w.a.id.0.to_string())],
            query: no_query,
            body: |_| json!({ "role": "member", "label": "Ana", "lifetime": "week" }),
            caller: Caller::Admin,
            success: StatusCode::CREATED,
        },
        Case {
            op: "DELETE /api/workspaces/{workspace_id}/invites/{invite_id}",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("invite_id", w.a.invite.0.to_string()),
                ]
            },
            query: no_query,
            body: no_body,
            caller: Caller::Admin,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/invites/{invite_id}/link",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("invite_id", w.a.invite.0.to_string()),
                ]
            },
            query: no_query,
            body: no_body,
            caller: Caller::Admin,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/auth/invites/preview",
            path: no_params,
            query: no_query,
            body: |w| json!({ "token": w.a.invite_token }),
            caller: Caller::Nobody,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/auth/invites/accept",
            path: no_params,
            query: no_query,
            body: |w| {
                json!({
                    "token": w.a.invite_token,
                    "account": {
                        "kind": "new",
                        "with": {
                            "email": "ana@example.org",
                            "display_name": "Ana",
                            "password": "correct horse",
                        },
                    },
                })
            },
            caller: Caller::Nobody,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/tokens",
            path: |w| vec![("workspace_id", w.a.id.0.to_string())],
            query: no_query,
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/tokens",
            path: |w| vec![("workspace_id", w.a.id.0.to_string())],
            query: no_query,
            body: |_| json!({ "name": "Script", "scope": "read", "lifetime": "month" }),
            caller: Caller::Member,
            success: StatusCode::CREATED,
        },
        Case {
            op: "DELETE /api/workspaces/{workspace_id}/tokens/{token_id}",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("token_id", w.a.token.0.to_string()),
                ]
            },
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/audit",
            path: |w| vec![("workspace_id", w.a.id.0.to_string())],
            query: no_query,
            body: no_body,
            caller: Caller::Admin,
            success: StatusCode::OK,
        },
    ]
}
