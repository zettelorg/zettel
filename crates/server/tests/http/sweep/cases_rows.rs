//! Reading the rows of a database.

use axum::http::StatusCode;
use serde_json::json;

use super::cases_bodies::on_page;
use super::world::{Caller, World};
use super::{Case, no_query};

/// A database that everybody can read, with a row.
pub(super) fn read_by_all(world: &World) -> Vec<(&'static str, String)> {
    on_page(world, world.databases.reading)
}

pub(super) fn cases() -> Vec<Case> {
    vec![Case {
        op: "POST /api/workspaces/{workspace_id}/databases/{page_id}/search",
        path: read_by_all,
        query: no_query,
        body: |w| {
            json!({
                "view_id": w.databases.shelf,
                "group_by": w.databases.genre,
                "filters": [{ "property": "Genre", "is": "any_of", "value": [w.databases.fiction] }],
                "today": "2026-05-01",
            })
        },
        caller: Caller::Guest,
        success: StatusCode::OK,
    }]
}
