//! Many rows of a database at once: changed, and downloaded.

use axum::http::StatusCode;
use serde_json::json;

use super::cases_databases::edited_by_members;
use super::cases_rows::read_by_all;
use super::world::Caller;
use super::{Case, no_body, no_query};

pub(super) fn cases() -> Vec<Case> {
    vec![
        Case {
            op: "PATCH /api/workspaces/{workspace_id}/databases/{page_id}/rows",
            path: edited_by_members,
            query: no_query,
            body: |w| {
                let status = w.databases.status.0.to_string();
                let seeds = json!({ "page_id": w.databases.seeds, "values": { status.clone(): w.databases.waiting } });
                let beds =
                    json!({ "page_id": w.databases.beds, "values": { status: "", "Estimate": 3 } });
                json!({ "rows": [seeds, beds] })
            },
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/databases/{page_id}/csv",
            path: read_by_all,
            query: |w| format!("?view_id={}&today=2026-05-01", w.databases.shelf.0),
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
    ]
}
