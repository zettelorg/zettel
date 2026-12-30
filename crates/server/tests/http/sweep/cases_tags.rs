//! The tags of a workspace, and those of its pages.

use axum::http::StatusCode;
use serde_json::json;
use zettel_api::TagId;

use super::cases_bodies::{edited_by_members, on_page, read_by_all};
use super::world::{Caller, World};
use super::{Case, after_the_start, in_workspace, no_body, no_query};

type Path = Vec<(&'static str, String)>;

fn with_tag(mut path: Path, tag: TagId) -> Path {
    path.push(("tag_id", tag.0.to_string()));
    path
}

/// A tag that is on a page which everybody can read.
fn seen_by_all(world: &World) -> Path {
    with_tag(in_workspace(world), world.tags.read_me)
}

pub(super) fn cases() -> Vec<Case> {
    vec![
        Case {
            op: "GET /api/workspaces/{workspace_id}/tags",
            path: in_workspace,
            query: |_| "?name=read".to_owned(),
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/tags",
            path: in_workspace,
            query: no_query,
            body: |_| json!({ "name": "Garden", "color": "green" }),
            caller: Caller::Member,
            success: StatusCode::CREATED,
        },
        Case {
            op: "PATCH /api/workspaces/{workspace_id}/tags/{tag_id}",
            path: seen_by_all,
            query: no_query,
            body: |_| json!({ "edit": "rename", "name": "Begin here" }),
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "DELETE /api/workspaces/{workspace_id}/tags/{tag_id}",
            path: seen_by_all,
            query: no_query,
            body: no_body,
            caller: Caller::Admin,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/tags/{tag_id}/pages",
            path: seen_by_all,
            query: after_the_start,
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/pages/{page_id}/tags",
            path: read_by_all,
            query: no_query,
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/tags",
            path: in_workspace,
            query: no_query,
            // By another case, and one that is on it.
            body: |w| {
                json!({
                    "page_ids": [w.pages.root, w.pages.child],
                    "add": ["READ ME"],
                    "remove": ["Internal"],
                })
            },
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "PUT /api/workspaces/{workspace_id}/pages/{page_id}/tags/{tag_id}",
            // The page does not have this one yet. It is on others of the space, where a program that may only
            // go in there knows it from.
            path: |w| with_tag(on_page(w, w.pages.root), w.tags.read_me),
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "DELETE /api/workspaces/{workspace_id}/pages/{page_id}/tags/{tag_id}",
            path: |w| with_tag(edited_by_members(w), w.tags.internal),
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::NO_CONTENT,
        },
    ]
}
