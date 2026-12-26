//! What is on a page: its blocks, as they are read, written and edited together.

use axum::http::StatusCode;

use super::world::{Caller, World};
use super::{Case, no_body, no_query};

/// The routes here whose handler is a stub.
pub(super) const NOT_BUILT: &[&str] = &[];

/// The page that everybody in the workspace can read.
fn read_by_all(world: &World) -> Vec<(&'static str, String)> {
    vec![
        ("workspace_id", world.a.id.0.to_string()),
        ("page_id", world.pages.extended.0.to_string()),
    ]
}

pub(super) fn cases() -> Vec<Case> {
    vec![Case {
        op: "GET /api/workspaces/{workspace_id}/pages/{page_id}/socket",
        path: read_by_all,
        query: no_query,
        body: no_body,
        caller: Caller::Guest,
        // Without what a WebSocket is opened with, it gets no further than this.
        success: StatusCode::UPGRADE_REQUIRED,
    }]
}
