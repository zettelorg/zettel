//! Databases: making one, its columns, its views, and rows that are made or moved.

use axum::http::StatusCode;
use serde_json::json;
use zettel_api::ViewId;

use super::cases_bodies::on_page;
use super::cases_properties::with_property;
use super::cases_rows::read_by_all;
use super::world::{Caller, World};
use super::{Case, in_workspace, no_body, no_query};

type Path = Vec<(&'static str, String)>;

/// A database that everybody but the guest edits.
pub(super) fn edited_by_members(world: &World) -> Path {
    on_page(world, world.databases.tasks)
}

fn with_view(mut path: Path, view: ViewId) -> Path {
    path.push(("view_id", view.0.to_string()));
    path
}

/// One of its two views.
fn view(world: &World) -> Path {
    with_view(edited_by_members(world), world.databases.table)
}

pub(super) fn cases() -> Vec<Case> {
    vec![
        Case {
            op: "POST /api/workspaces/{workspace_id}/databases",
            path: in_workspace,
            query: no_query,
            body: |w| {
                let columns = json!([
                    { "name": "Status", "kind": "select", "options": ["To read", "Read"] },
                    { "name": "Of", "kind": "relation", "relates_to": w.databases.reading },
                ]);
                json!({ "parent_page_id": w.pages.root, "title": "Books", "columns": columns })
            },
            caller: Caller::Member,
            success: StatusCode::CREATED,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/databases/{page_id}",
            path: read_by_all,
            query: no_query,
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/{page_id}/database",
            // The pages right below it are plain ones.
            path: |w| on_page(w, w.pages.root),
            query: no_query,
            body: no_body,
            caller: Caller::Owner,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/databases/{page_id}/rows",
            path: edited_by_members,
            query: no_query,
            body: |w| {
                json!({
                    "title": "Weed the beds",
                    "after_page_id": w.databases.seeds,
                    "values": { "Status": w.databases.doing, "due": "2026-05-01", "Who": "me" },
                })
            },
            caller: Caller::Member,
            success: StatusCode::CREATED,
        },
        Case {
            op: "PATCH /api/workspaces/{workspace_id}/databases/{page_id}/rows/{row_page_id}",
            path: |w| {
                let mut path = edited_by_members(w);
                path.push(("row_page_id", w.databases.seeds.0.to_string()));
                path
            },
            query: no_query,
            body: |w| {
                let status = w.databases.status.0.to_string();
                json!({
                    "values": { status.clone(): w.databases.waiting },
                    "expected": { status: "Doing" },
                    "after_page_id": w.databases.beds,
                })
            },
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/databases/{page_id}/columns",
            path: edited_by_members,
            query: no_query,
            body: |w| {
                json!({
                    "name": "Effort",
                    "kind": "number",
                    "after_property_id": w.databases.status,
                })
            },
            caller: Caller::Member,
            success: StatusCode::CREATED,
        },
        Case {
            op: "PATCH /api/workspaces/{workspace_id}/databases/{page_id}/columns/{property_id}",
            path: |w| with_property(edited_by_members(w), w.databases.status),
            query: no_query,
            body: |_| json!({ "position": "last" }),
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "DELETE /api/workspaces/{workspace_id}/databases/{page_id}/columns/{property_id}",
            // A property of the workspace, which is a column of both databases.
            path: |w| with_property(edited_by_members(w), w.databases.priority),
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/databases/{page_id}/views",
            path: edited_by_members,
            query: no_query,
            body: |w| {
                let filters = json!([
                    { "property": "Status", "is": "any_of", "value": [w.databases.doing] },
                    { "field": "title", "is": "contains", "value": "seed" },
                ]);
                json!({
                    "name": "Everything",
                    "layout": "board",
                    "group_by": w.databases.status,
                    "filters": filters,
                    "sorts": [{ "property": w.databases.due }],
                    "column_order": ["Who"],
                    "hidden": ["Shop"],
                    "widths": [{ "property": "Who", "width": 240 }, { "field": "title", "width": 320 }],
                    "after_view_id": w.databases.table,
                })
            },
            caller: Caller::Member,
            success: StatusCode::CREATED,
        },
        Case {
            op: "PATCH /api/workspaces/{workspace_id}/databases/{page_id}/views/{view_id}",
            path: view,
            query: no_query,
            body: |_| json!({ "name": "All of them", "sorts": [{ "field": "title" }] }),
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "DELETE /api/workspaces/{workspace_id}/databases/{page_id}/views/{view_id}",
            path: view,
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::NO_CONTENT,
        },
    ]
}
