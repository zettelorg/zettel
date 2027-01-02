//! The assistant: connections of the server, the choice of a workspace, and agreements.

use axum::http::StatusCode;
use serde_json::{Value, json};
use zettel_api::TextHelpId;
use zettel_test_support::fixtures::AssistantWorld;

use super::cases_bodies::on_page;
use super::world::{Caller, World};
use super::{Case, after_the_newest, in_workspace, no_body, no_params, no_query};

fn connection(w: &World) -> Vec<(&'static str, String)> {
    vec![("connection_id", w.assistant.connection.0.to_string())]
}

fn conversation(w: &World) -> Vec<(&'static str, String)> {
    vec![
        ("workspace_id", w.a.id.0.to_string()),
        ("conversation_id", w.conversation.0.to_string()),
    ]
}

fn turn(w: &World) -> Vec<(&'static str, String)> {
    let mut path = conversation(w);
    path.push(("turn_id", w.turn.clone()));
    path
}

/// Help that nobody has asked for: it is in the memory of a server, and none was asked in the sweep.
fn help(w: &World) -> Vec<(&'static str, String)> {
    let mut path = on_page(w, w.pages.root);
    path.push(("help_id", TextHelpId::generate().0.to_string()));
    path
}

fn input(_: &World) -> Value {
    json!({
        "name": "At home",
        "provider": "compatible",
        "address": "http://127.0.0.1:9/v1",
        "key": { "change": "none" },
        "models": [AssistantWorld::MODEL, "made-up-small"],
        "reach": { "to": "made_by_admins" },
        "person_daily_tokens": 300_000,
        "workspace_daily_tokens": 3_000_000,
    })
}

pub(super) fn cases() -> Vec<Case> {
    vec![
        Case {
            op: "GET /api/admin/assistant",
            path: no_params,
            query: no_query,
            body: no_body,
            caller: Caller::InstanceAdmin,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/admin/assistant/connections",
            path: no_params,
            query: no_query,
            body: input,
            caller: Caller::InstanceAdmin,
            success: StatusCode::CREATED,
        },
        Case {
            op: "PUT /api/admin/assistant/connections/{connection_id}",
            path: connection,
            query: no_query,
            body: input,
            caller: Caller::InstanceAdmin,
            success: StatusCode::OK,
        },
        Case {
            op: "DELETE /api/admin/assistant/connections/{connection_id}",
            path: connection,
            query: no_query,
            body: no_body,
            caller: Caller::InstanceAdmin,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "POST /api/admin/assistant/connections/{connection_id}/check",
            path: connection,
            query: no_query,
            body: |_| json!({ "model": null }),
            caller: Caller::InstanceAdmin,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "GET /api/admin/meaning",
            path: no_params,
            query: no_query,
            body: no_body,
            caller: Caller::InstanceAdmin,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/admin/meaning/trial",
            path: no_params,
            query: no_query,
            body: |w| json!({ "connection_id": w.assistant.connection, "model": "bge-m3" }),
            caller: Caller::InstanceAdmin,
            success: StatusCode::OK,
        },
        Case {
            op: "PUT /api/admin/meaning",
            path: no_params,
            query: no_query,
            body: |_| json!({ "reader": "built_in" }),
            caller: Caller::InstanceAdmin,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/search/meaning",
            path: in_workspace,
            query: no_query,
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/assistant",
            path: in_workspace,
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "PUT /api/workspaces/{workspace_id}/assistant/agreement",
            path: in_workspace,
            query: no_query,
            body: |_| json!({ "origin": AssistantWorld::ORIGIN }),
            caller: Caller::Admin,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "DELETE /api/workspaces/{workspace_id}/assistant/agreement",
            path: in_workspace,
            query: no_query,
            body: no_body,
            caller: Caller::Owner,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/assistant/settings",
            path: in_workspace,
            query: no_query,
            body: no_body,
            caller: Caller::Admin,
            success: StatusCode::OK,
        },
        Case {
            op: "PUT /api/workspaces/{workspace_id}/assistant/settings",
            path: in_workspace,
            query: no_query,
            body: |w| {
                let connection = w.assistant.connection;
                json!({ "choice": { "connection_id": connection, "model": AssistantWorld::MODEL } })
            },
            caller: Caller::Admin,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "PUT /api/workspaces/{workspace_id}/spaces/{space_id}/assistant",
            path: |w| {
                vec![
                    ("workspace_id", w.a.id.0.to_string()),
                    ("space_id", w.pages.team.id.0.to_string()),
                ]
            },
            query: no_query,
            body: |_| json!({ "assistant": "closed" }),
            caller: Caller::Owner,
            success: StatusCode::OK,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/assistant/conversations",
            path: in_workspace,
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/assistant/conversations",
            path: in_workspace,
            query: no_query,
            body: |_| json!({ "title": "What is due this week" }),
            caller: Caller::Member,
            success: StatusCode::CREATED,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/assistant/conversations/{conversation_id}",
            path: conversation,
            query: after_the_newest,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "PATCH /api/workspaces/{workspace_id}/assistant/conversations/{conversation_id}",
            path: conversation,
            query: no_query,
            body: |_| json!({ "title": "Rent and the rest" }),
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/assistant/conversations/{conversation_id}/turns",
            path: conversation,
            query: no_query,
            body: |w| json!({ "question": "And the deposit?", "instead_of": w.turn }),
            caller: Caller::Member,
            success: StatusCode::ACCEPTED,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/assistant/conversations/{conversation_id}/turns/{turn_id}",
            path: turn,
            // It has ended, so nobody waits for more.
            query: |_| "?seen=3".to_owned(),
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/assistant/conversations/{conversation_id}/turns/{turn_id}/stop",
            path: turn,
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/{page_id}/text-help",
            path: |w| on_page(w, w.pages.root),
            query: no_query,
            body: |_| {
                let text = json!([{ "type": "text", "text": "Teh plan", "marks": [] }]);
                let block = json!({ "id": "a", "indent": 0, "content": { "type": "paragraph", "text": text } });
                json!({ "task": "correct", "blocks": [block], "before": [] })
            },
            caller: Caller::Member,
            success: StatusCode::ACCEPTED,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/pages/{page_id}/text-help/{help_id}",
            path: help,
            query: |_| "?seen=3".to_owned(),
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::NOT_FOUND,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/{page_id}/text-help/{help_id}/stop",
            path: help,
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::NOT_FOUND,
        },
        Case {
            op: "DELETE /api/workspaces/{workspace_id}/assistant/conversations/{conversation_id}",
            path: conversation,
            query: no_query,
            body: no_body,
            caller: Caller::Member,
            success: StatusCode::NO_CONTENT,
        },
    ]
}
