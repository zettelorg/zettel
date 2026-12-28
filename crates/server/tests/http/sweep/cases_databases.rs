//! Databases: making one, its columns, its views, and rows that are made or moved.

use axum::http::StatusCode;
use serde_json::json;
use zettel_api::{ViewId, ViewSetup};

use super::cases_bodies::on_page;
use super::cases_properties::with_property;
use super::cases_rows::read_by_all;
use super::world::{Caller, World};
use super::{Case, in_workspace, no_body, no_query};

type Path = Vec<(&'static str, String)>;

/// The routes here whose handler is a stub.
pub(super) const NOT_BUILT: &[&str] = &[
    "POST /api/workspaces/{workspace_id}/databases",
    "GET /api/workspaces/{workspace_id}/databases/{page_id}",
    "POST /api/workspaces/{workspace_id}/pages/{page_id}/database",
    "POST /api/workspaces/{workspace_id}/databases/{page_id}/rows",
    "PATCH /api/workspaces/{workspace_id}/databases/{page_id}/rows/{row_page_id}",
    "POST /api/workspaces/{workspace_id}/databases/{page_id}/columns",
    "PATCH /api/workspaces/{workspace_id}/databases/{page_id}/columns/{property_id}",
    "DELETE /api/workspaces/{workspace_id}/databases/{page_id}/columns/{property_id}",
    "POST /api/workspaces/{workspace_id}/databases/{page_id}/views",
    "PATCH /api/workspaces/{workspace_id}/databases/{page_id}/views/{view_id}",
    "DELETE /api/workspaces/{workspace_id}/databases/{page_id}/views/{view_id}",
];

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
            body: |w| json!({ "parent": { "in": "page", "page_id": w.pages.root }, "order": { "to": "last" }, "title": "Books", "icon": null }),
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
                    "order": { "to": "after", "page_id": w.databases.seeds },
                    "values": [],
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
                let status = w.databases.status;
                let edit = json!({ "edit": "set_option", "option_id": w.databases.doing });
                json!({
                    "values": [{ "property_id": status, "edit": edit }],
                    "order": { "order": "to", "to": { "to": "last" } },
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
                    "column": "new",
                    "property": { "name": "Effort", "kind": { "kind": "number" } },
                    "to": { "to": "after", "property_id": w.databases.status },
                })
            },
            caller: Caller::Member,
            success: StatusCode::CREATED,
        },
        Case {
            op: "PATCH /api/workspaces/{workspace_id}/databases/{page_id}/columns/{property_id}",
            path: |w| with_property(edited_by_members(w), w.databases.status),
            query: no_query,
            body: |_| json!({ "to": { "to": "last" } }),
            caller: Caller::Member,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "DELETE /api/workspaces/{workspace_id}/databases/{page_id}/columns/{property_id}",
            // A property of the workspace, which is a column of both databases.
            path: |w| with_property(edited_by_members(w), w.databases.priority),
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/databases/{page_id}/views",
            path: edited_by_members,
            query: no_query,
            body: |w| {
                json!({
                    "name": "Everything",
                    "setup": ViewSetup::table(),
                    "to": { "to": "after", "view_id": w.databases.table },
                })
            },
            caller: Caller::Member,
            success: StatusCode::CREATED,
        },
        Case {
            op: "PATCH /api/workspaces/{workspace_id}/databases/{page_id}/views/{view_id}",
            path: view,
            query: no_query,
            body: |_| json!({ "edit": "rename", "name": "All of them" }),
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
