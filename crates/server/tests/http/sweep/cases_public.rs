//! Public links: for the people who make them, and for whoever has one.

use axum::http::StatusCode;
use serde_json::json;

use super::world::{Caller, World};
use super::{Case, after_the_newest, in_workspace, no_body, no_query};

/// The page of the member that has a link already.
fn restricted(w: &World) -> Vec<(&'static str, String)> {
    vec![
        ("workspace_id", w.a.id.0.to_string()),
        ("page_id", w.pages.restricted.0.to_string()),
    ]
}

/// That link. The server keeps its address.
fn link(w: &World) -> Vec<(&'static str, String)> {
    let link = ("link_id", w.public.restricted_link.0.to_string());
    restricted(w).into_iter().chain([link]).collect()
}

/// The first page of the link, and the way into its text.
fn open(w: &World) -> Vec<(&'static str, String)> {
    vec![
        ("secret", w.public.secret.clone()),
        ("page_id", w.public.open.0.to_string()),
    ]
}

pub(super) fn cases() -> Vec<Case> {
    vec![
        Case {
            op: "GET /api/workspaces/{workspace_id}/pages/{page_id}/public-links",
            path: restricted,
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/{page_id}/public-links",
            path: restricted,
            query: no_query,
            body: |_| json!({ "name": "For the tax office", "shows": "page_and_below", "ends_at": null }),
            caller: Caller::Member,
            success: StatusCode::CREATED,
        },
        Case {
            op: "DELETE /api/workspaces/{workspace_id}/pages/{page_id}/public-links",
            path: restricted,
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "PATCH /api/workspaces/{workspace_id}/pages/{page_id}/public-links/{link_id}",
            path: link,
            query: no_query,
            body: |_| json!({ "name": "For the board", "shows": "page", "ends_at": "2126-12-25T00:00:00.000000Z" }),
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "DELETE /api/workspaces/{workspace_id}/pages/{page_id}/public-links/{link_id}",
            path: link,
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/{page_id}/public-links/{link_id}/address",
            path: link,
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/{page_id}/public-links/{link_id}/address/read",
            path: link,
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/{page_id}/public-links/{link_id}/keeper",
            path: link,
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/public-links",
            path: in_workspace,
            query: after_the_newest,
            body: no_body,
            caller: Caller::Admin,
            success: StatusCode::OK,
        },
        Case {
            op: "DELETE /api/workspaces/{workspace_id}/public-links/{link_id}",
            path: |w| {
                let link = ("link_id", w.public.restricted_link.0.to_string());
                in_workspace(w).into_iter().chain([link]).collect()
            },
            query: no_query,
            body: no_body,
            caller: Caller::Admin,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "PUT /api/workspaces/{workspace_id}/public-links",
            path: in_workspace,
            query: no_query,
            body: |_| json!({ "public_links": "off" }),
            caller: Caller::Admin,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "GET /api/shared/{secret}",
            path: |w| vec![("secret", w.public.secret.clone())],
            query: no_query,
            body: no_body,
            caller: Caller::Nobody,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/shared/{secret}/pages/{page_id}",
            path: open,
            query: no_query,
            body: no_body,
            caller: Caller::Nobody,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/shared/{secret}/pages/{page_id}/below",
            path: open,
            query: |w| format!("?after={}&limit=20", w.public.inside.0),
            body: no_body,
            caller: Caller::Nobody,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/shared/{secret}/pages/{page_id}/rows",
            path: |w| {
                vec![
                    ("secret", w.public.values_secret().to_owned()),
                    ("page_id", w.databases.tasks.0.to_string()),
                ]
            },
            query: |w| {
                let (board, doing, seeds) =
                    (w.databases.board, w.databases.doing, w.databases.seeds);
                format!(
                    "?view_id={}&group={}&today=2026-05-01&after={}&limit=20",
                    board.0, doing.0, seeds.0
                )
            },
            body: no_body,
            caller: Caller::Nobody,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/shared/{secret}/pages/{page_id}/files/{file_id}",
            path: |w| {
                let file = ("file_id", w.public.picture.0.to_string());
                open(w).into_iter().chain([file]).collect()
            },
            query: |_| "?disposition=inline".to_owned(),
            body: no_body,
            caller: Caller::Nobody,
            success: StatusCode::OK,
        },
    ]
}
