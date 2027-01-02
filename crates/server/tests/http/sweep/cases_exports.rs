//! Exports.

use axum::http::StatusCode;

use super::cases_bodies::read_by_all;
use super::given::in_workspace;
use super::world::Caller;
use super::{Case, no_body, no_query};

pub(super) fn cases() -> Vec<Case> {
    vec![
        Case {
            op: "GET /api/workspaces/{workspace_id}/export",
            path: in_workspace,
            query: |_| "?format=html".to_owned(),
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/spaces/{space_id}/export",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("space_id", w.pages.team.id.0.to_string()),
                ]
            },
            query: |_| "?format=markdown".to_owned(),
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/pages/{page_id}/export",
            path: read_by_all,
            query: |_| "?format=html".to_owned(),
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/export/state",
            path: in_workspace,
            query: no_query,
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
    ]
}
