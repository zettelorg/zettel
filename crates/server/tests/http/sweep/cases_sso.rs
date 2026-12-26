//! Signing in through a provider. The swept server has none, so whatever names one is unknown.

use axum::http::StatusCode;
use serde_json::json;
use zettel_test_support::fixtures::World;

use super::world::Caller;
use super::{Area, Case, no_body, no_params, no_query};

/// Routes whose handler is still a stub. The sweep fails on one that answers, so the list can only
/// get shorter.
const NOT_BUILT: &[&str] = &[
    "GET /api/auth/methods",
    "POST /api/auth/sso/{provider}/start",
    "GET /api/auth/sso/{provider}/callback",
    "GET /api/auth/connect",
    "POST /api/auth/connect",
    "DELETE /api/auth/connect",
    "POST /api/auth/sso/{provider}/logout",
    "GET /api/me/sign-in",
    "DELETE /api/me/sign-in/{provider}",
    "GET /api/admin/sso",
];

pub(super) fn area() -> Area {
    Area {
        cases: cases(),
        not_built: NOT_BUILT,
    }
}

fn provider(_: &World) -> Vec<(&'static str, String)> {
    vec![("provider", "oidc".to_owned())]
}

fn cases() -> Vec<Case> {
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
            body: |_| json!({ "provider_email": null }),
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
    ]
}
