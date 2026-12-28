//! Previews of links.

use axum::http::StatusCode;
use serde_json::json;

use super::cases_bodies::{edited_by_members, read_by_all};
use super::world::Caller;
use super::{Case, after_the_start, no_body, no_params, no_query};

pub(super) fn cases() -> Vec<Case> {
    vec![
        Case {
            op: "GET /api/workspaces/{workspace_id}/pages/{page_id}/link-previews",
            path: read_by_all,
            query: after_the_start,
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/{page_id}/link-previews",
            path: edited_by_members,
            query: no_query,
            body: |_| json!({ "href": "https://example.org/a" }),
            caller: Caller::Member,
            success: StatusCode::ACCEPTED,
        },
        Case {
            op: "GET /api/admin/link-previews",
            path: no_params,
            query: no_query,
            body: no_body,
            caller: Caller::InstanceAdmin,
            success: StatusCode::OK,
        },
    ]
}
