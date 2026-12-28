//! Many rows of a database at once: changed, and downloaded.

use axum::http::StatusCode;
use serde_json::json;

use super::cases_databases::edited_by_members;
use super::cases_rows::read_by_all;
use super::world::Caller;
use super::{Case, no_body, no_query};

/// The routes here whose handler is a stub.
pub(super) const NOT_BUILT: &[&str] = &[
    "PATCH /api/workspaces/{workspace_id}/databases/{page_id}/rows",
    "GET /api/workspaces/{workspace_id}/databases/{page_id}/csv",
];

pub(super) fn cases() -> Vec<Case> {
    vec![
        Case {
            op: "PATCH /api/workspaces/{workspace_id}/databases/{page_id}/rows",
            path: edited_by_members,
            query: no_query,
            body: |w| {
                let (row, status) = (w.databases.seeds, w.databases.status);
                let edit = json!({ "edit": "set_option", "option_id": w.databases.doing });
                let change = json!({ "property_id": status, "edit": edit });
                json!({ "changes": [{ "page_id": row, "change": change }] })
            },
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/databases/{page_id}/csv",
            path: read_by_all,
            query: |w| format!("?view={}", w.databases.shelf.0),
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
    ]
}
