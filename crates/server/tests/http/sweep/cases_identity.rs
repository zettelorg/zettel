//! Health, the session, the account and the instance admin.

use axum::http::StatusCode;
use serde_json::json;
use zettel_test_support::fixtures::PASSWORD;

use super::world::Caller;
use super::{Case, after_the_newest, id_of, no_body, no_params, no_query};

pub(super) fn cases() -> Vec<Case> {
    vec![
        Case {
            op: "GET /api/health",
            path: no_params,
            query: no_query,
            body: no_body,
            caller: Caller::Nobody,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/ready",
            path: no_params,
            query: no_query,
            body: no_body,
            caller: Caller::Nobody,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/info",
            path: no_params,
            query: no_query,
            body: no_body,
            caller: Caller::Nobody,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/session",
            path: no_params,
            query: no_query,
            body: no_body,
            caller: Caller::Nobody,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/setup",
            path: no_params,
            query: no_query,
            body: |_| {
                json!({
                    "token": "ab".repeat(32),
                    "email": "ana@example.org",
                    "display_name": "Ana",
                    "password": "correct horse",
                    "workspace_name": "Family",
                })
            },
            caller: Caller::Nobody,
            // Every world is claimed already.
            success: StatusCode::CONFLICT,
        },
        Case {
            op: "POST /api/auth/login",
            path: no_params,
            query: no_query,
            body: |w| json!({ "email": w.a.guest.email, "password": PASSWORD, "kind": "command_line" }),
            caller: Caller::Nobody,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/auth/logout",
            path: no_params,
            query: no_query,
            body: no_body,
            caller: Caller::Nobody,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "POST /api/auth/password-reset",
            path: no_params,
            query: no_query,
            body: |w| json!({ "token": w.reset_token, "password": "battery staple" }),
            caller: Caller::Nobody,
            success: StatusCode::OK,
        },
        Case {
            op: "PATCH /api/me",
            path: no_params,
            query: no_query,
            body: |_| json!({ "display_name": "Ana" }),
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "PUT /api/me/password",
            path: no_params,
            query: no_query,
            body: |_| json!({ "current": PASSWORD, "new": "battery staple" }),
            caller: Caller::Guest,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "GET /api/me/sessions",
            path: no_params,
            query: no_query,
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "DELETE /api/me/sessions",
            path: no_params,
            query: no_query,
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "DELETE /api/me/sessions/{session_id}",
            path: |w| vec![("session_id", w.a.guest.session.0.to_string())],
            query: no_query,
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "GET /api/admin/users",
            path: no_params,
            query: no_query,
            body: no_body,
            caller: Caller::InstanceAdmin,
            success: StatusCode::OK,
        },
        Case {
            op: "PATCH /api/admin/users/{user_id}",
            path: |w| vec![("user_id", id_of(&w.a.member))],
            query: no_query,
            body: |_| json!({ "change": "disable" }),
            caller: Caller::InstanceAdmin,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/admin/users/{user_id}/reset-link",
            path: |w| vec![("user_id", id_of(&w.a.member))],
            query: no_query,
            body: no_body,
            caller: Caller::InstanceAdmin,
            success: StatusCode::CREATED,
        },
        Case {
            op: "GET /api/admin/workspaces",
            path: no_params,
            query: no_query,
            body: no_body,
            caller: Caller::InstanceAdmin,
            success: StatusCode::OK,
        },
        Case {
            op: "DELETE /api/admin/workspaces/{workspace_id}",
            path: |w| vec![("workspace_id", w.a.id.0.to_string())],
            query: |w| format!("?confirm={}", w.a.slug),
            body: no_body,
            caller: Caller::InstanceAdmin,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "GET /api/admin/audit",
            path: no_params,
            query: after_the_newest,
            body: no_body,
            caller: Caller::InstanceAdmin,
            success: StatusCode::OK,
        },
    ]
}
