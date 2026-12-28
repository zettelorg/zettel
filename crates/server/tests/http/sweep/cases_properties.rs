//! Properties, their options, and what pages have of them.

use axum::http::StatusCode;
use serde_json::json;
use zettel_api::{OptionId, PropertyId};

use super::cases_bodies::on_page;
use super::world::{Caller, World};
use super::{Case, in_workspace, no_body, no_query};

type Path = Vec<(&'static str, String)>;

/// The routes here whose handler is a stub.
pub(super) const NOT_BUILT: &[&str] = &[
    "GET /api/workspaces/{workspace_id}/properties",
    "POST /api/workspaces/{workspace_id}/properties",
    "PATCH /api/workspaces/{workspace_id}/properties/{property_id}",
    "DELETE /api/workspaces/{workspace_id}/properties/{property_id}",
    "POST /api/workspaces/{workspace_id}/properties/{property_id}/restore",
    "POST /api/workspaces/{workspace_id}/properties/{property_id}/options",
    "PATCH /api/workspaces/{workspace_id}/properties/{property_id}/options/{option_id}",
    "DELETE /api/workspaces/{workspace_id}/properties/{property_id}/options/{option_id}",
    "GET /api/workspaces/{workspace_id}/pages/{page_id}/properties",
    "PATCH /api/workspaces/{workspace_id}/pages/{page_id}/properties/{property_id}",
];

pub(super) fn with_property(mut path: Path, property: PropertyId) -> Path {
    path.push(("property_id", property.0.to_string()));
    path
}

fn with_option(mut path: Path, option: OptionId) -> Path {
    path.push(("option_id", option.0.to_string()));
    path
}

/// A select that is a column of a database which everybody but the guest edits.
fn column(world: &World) -> Path {
    with_property(in_workspace(world), world.databases.status)
}

/// An option of it.
fn option(world: &World) -> Path {
    with_option(column(world), world.databases.doing)
}

pub(super) fn cases() -> Vec<Case> {
    vec![
        Case {
            op: "GET /api/workspaces/{workspace_id}/properties",
            path: in_workspace,
            query: no_query,
            body: no_body,
            // A page that the guest reads has a value of one.
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/properties",
            path: in_workspace,
            query: no_query,
            body: |_| json!({ "name": "Effort", "kind": { "kind": "number" } }),
            caller: Caller::Member,
            success: StatusCode::CREATED,
        },
        Case {
            op: "PATCH /api/workspaces/{workspace_id}/properties/{property_id}",
            path: column,
            query: no_query,
            body: |_| json!({ "edit": "rename", "name": "State" }),
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "DELETE /api/workspaces/{workspace_id}/properties/{property_id}",
            path: column,
            query: no_query,
            body: no_body,
            caller: Caller::Owner,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/properties/{property_id}/restore",
            // A column that was deleted a day ago.
            path: |w| with_property(in_workspace(w), w.databases.removed),
            query: no_query,
            body: no_body,
            caller: Caller::Owner,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/properties/{property_id}/options",
            path: column,
            query: no_query,
            body: |w| {
                json!({
                    "name": "Blocked",
                    "color": { "color": "this", "is": "rose" },
                    "to": { "to": "after", "option_id": w.databases.doing },
                })
            },
            caller: Caller::Member,
            success: StatusCode::CREATED,
        },
        Case {
            op: "PATCH /api/workspaces/{workspace_id}/properties/{property_id}/options/{option_id}",
            path: option,
            query: no_query,
            body: |_| json!({ "edit": "rename", "name": "Under way" }),
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "DELETE /api/workspaces/{workspace_id}/properties/{property_id}/options/{option_id}",
            path: option,
            query: no_query,
            body: no_body,
            caller: Caller::Owner,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/pages/{page_id}/properties",
            // A row that everybody can read: it has the columns of its database.
            path: |w| on_page(w, w.databases.novel),
            query: no_query,
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "PATCH /api/workspaces/{workspace_id}/pages/{page_id}/properties/{property_id}",
            // A property of the workspace, which a row of every database can have a value of.
            path: |w| with_property(on_page(w, w.databases.seeds), w.databases.priority),
            query: no_query,
            body: |w| json!({ "edit": "set_option", "option_id": w.databases.low }),
            caller: Caller::Member,
            success: StatusCode::OK,
        },
    ]
}
