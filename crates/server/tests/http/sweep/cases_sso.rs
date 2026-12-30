//! Signing in through a provider. The swept server has none, so whatever names one is unknown.

use axum::http::StatusCode;
use serde_json::json;

use super::world::{Caller, World};
use super::{Case, no_body, no_params, no_query};

fn provider(_: &World) -> Vec<(&'static str, String)> {
    vec![("provider", "oidc".to_owned())]
}

fn new_rule() -> serde_json::Value {
    json!({ "edit": "add", "rule": {
        "gives": "group", "group": "parents", "workspace": "a", "fills": "Friends",
    } })
}

pub(super) fn cases() -> Vec<Case> {
    vec![
        Case {
            op: "GET /api/auth/methods",
            path: no_params,
            query: no_query,
            body: no_body,
            caller: Caller::Nobody,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/auth/sso/{provider}/start",
            path: provider,
            query: no_query,
            body: |_| json!({ "purpose": "sign_in", "return_to": "/" }),
            caller: Caller::Nobody,
            success: StatusCode::NOT_FOUND,
        },
        Case {
            op: "GET /api/auth/sso/{provider}/callback",
            path: provider,
            query: |_| "?code=x&state=y".to_owned(),
            body: no_body,
            caller: Caller::Nobody,
            success: StatusCode::SEE_OTHER,
        },
        Case {
            op: "GET /api/auth/connect",
            path: no_params,
            query: no_query,
            body: no_body,
            caller: Caller::Nobody,
            // No case has the cookie that names a question.
            success: StatusCode::NOT_FOUND,
        },
        Case {
            op: "POST /api/auth/connect",
            path: no_params,
            query: no_query,
            body: |_| json!({ "id": zettel_api::ConnectionId::generate() }),
            caller: Caller::Nobody,
            success: StatusCode::NOT_FOUND,
        },
        Case {
            op: "DELETE /api/auth/connect",
            path: no_params,
            query: no_query,
            body: no_body,
            caller: Caller::Nobody,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "GET /api/auth/app",
            path: no_params,
            query: no_query,
            body: no_body,
            caller: Caller::Nobody,
            // The same.
            success: StatusCode::NOT_FOUND,
        },
        Case {
            op: "POST /api/auth/app",
            path: no_params,
            query: no_query,
            body: |_| json!({ "id": zettel_api::AppSignInId::generate(), "answer": "yes" }),
            caller: Caller::Nobody,
            success: StatusCode::NOT_FOUND,
        },
        Case {
            op: "POST /api/auth/app/session",
            path: no_params,
            query: no_query,
            body: |_| json!({ "purpose": "sign_in", "code": "ab".repeat(32), "verifier": "ab".repeat(32) }),
            caller: Caller::Nobody,
            // It says that the code is worth nothing. `sso/app` has one that is worth something.
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/auth/sso/{provider}/logout",
            path: provider,
            query: no_query,
            body: no_body,
            caller: Caller::Nobody,
            success: StatusCode::NOT_FOUND,
        },
        Case {
            op: "GET /api/me/sign-in",
            path: no_params,
            query: no_query,
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "DELETE /api/me/sign-in/{provider}",
            path: provider,
            query: no_query,
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::NOT_FOUND,
        },
        Case {
            op: "GET /api/admin/sso",
            path: no_params,
            query: no_query,
            body: no_body,
            caller: Caller::InstanceAdmin,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/admin/sso/rules",
            path: no_params,
            query: no_query,
            body: no_body,
            caller: Caller::InstanceAdmin,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/admin/sso/rules/preview",
            path: no_params,
            query: no_query,
            body: |_| new_rule(),
            caller: Caller::InstanceAdmin,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/admin/sso/rules",
            path: no_params,
            query: no_query,
            body: |_| json!({ "edit": new_rule(), "seen": "nothing" }),
            caller: Caller::InstanceAdmin,
            success: StatusCode::CONFLICT,
        },
        Case {
            op: "GET /api/admin/sso/scim",
            path: no_params,
            query: no_query,
            body: no_body,
            caller: Caller::InstanceAdmin,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/admin/sso/scim/secret",
            path: no_params,
            query: no_query,
            body: |_| json!({ "before": "ends_now" }),
            caller: Caller::InstanceAdmin,
            success: StatusCode::NOT_FOUND,
        },
        Case {
            op: "DELETE /api/admin/sso/scim",
            path: no_params,
            query: no_query,
            body: no_body,
            caller: Caller::InstanceAdmin,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "POST /api/admin/sso/scim/held",
            path: no_params,
            query: no_query,
            body: |_| json!({ "decision": "keep", "seen": "nothing" }),
            caller: Caller::InstanceAdmin,
            // Nobody is held.
            success: StatusCode::CONFLICT,
        },
    ]
}
