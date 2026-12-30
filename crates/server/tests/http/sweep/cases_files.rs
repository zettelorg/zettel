//! The files of a page.

use axum::http::StatusCode;
use serde_json::json;

use super::cases_bodies::{edited_by_members, read_by_all};
use super::rooms::A_FILE;
use super::world::Caller;
use super::{Case, after_the_start, no_body, no_query};

pub(super) fn cases() -> Vec<Case> {
    vec![
        Case {
            op: "GET /api/workspaces/{workspace_id}/pages/{page_id}/files",
            path: read_by_all,
            query: after_the_start,
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/{page_id}/files",
            path: edited_by_members,
            // That the page shows the file is another commit, on a server with rooms: see `files/shown.rs`.
            query: |_| "?name=notes.txt&show=false".to_owned(),
            // Of a route that takes bytes, the string itself is the body.
            body: |_| json!("The bytes of a file"),
            caller: Caller::Member,
            success: StatusCode::CREATED,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/{page_id}/files/fetch",
            path: edited_by_members,
            query: no_query,
            body: |_| json!({ "url": A_FILE, "name": "notes.txt", "show": false }),
            caller: Caller::Member,
            success: StatusCode::CREATED,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/{page_id}/files/copy",
            path: edited_by_members,
            query: no_query,
            body: |w| json!({ "from_page_id": w.pages.extended, "file_ids": [w.bodies.file] }),
            // More people read the other page, so this shows the file to nobody new.
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/pages/{page_id}/files/{file_id}",
            path: |w| {
                let mut path = read_by_all(w);
                path.push(("file_id", w.bodies.file.0.to_string()));
                path
            },
            query: |_| "?disposition=inline".to_owned(),
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
    ]
}
