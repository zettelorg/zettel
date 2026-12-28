//! Reading the rows of a database.

use axum::http::StatusCode;
use serde_json::json;

use super::cases_bodies::on_page;
use super::world::{Caller, World};
use super::{Case, no_query};

/// The routes here whose handler is a stub.
pub(super) const NOT_BUILT: &[&str] = &[
    "POST /api/workspaces/{workspace_id}/databases/{page_id}/search",
    "POST /api/workspaces/{workspace_id}/databases/{page_id}/count",
];

/// A database that everybody can read, with a row.
pub(super) fn read_by_all(world: &World) -> Vec<(&'static str, String)> {
    on_page(world, world.databases.reading)
}

pub(super) fn cases() -> Vec<Case> {
    vec![
        Case {
            op: "POST /api/workspaces/{workspace_id}/databases/{page_id}/search",
            path: read_by_all,
            query: no_query,
            body: |w| {
                json!({
                    "by": { "by": "view", "view_id": w.databases.shelf },
                    "wanted": { "wanted": "first" },
                    "today": { "today": "utc" },
                })
            },
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/databases/{page_id}/count",
            path: read_by_all,
            query: no_query,
            body: |w| {
                json!({
                    "by": { "by": "view", "view_id": w.databases.shelf },
                    "today": { "today": "utc" },
                })
            },
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
    ]
}
