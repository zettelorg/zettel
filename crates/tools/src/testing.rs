//! The document of the API, callers, and an API that only writes down what it is asked.

use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::body::to_bytes;
use axum::extract::{ConnectInfo, Request};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse as _, Response};
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use zettel_api::{TokenActivityId, TokenScope, WorkspaceId};
use zettel_ops::Catalog;

use crate::api::Api;
use crate::failure::Failure;
use crate::reply::Reply;
use crate::tools::Tools;
use crate::{Caller, ToolCall};

/// The document as it is committed, which `check:gen` holds to the routes.
pub(crate) fn catalog_of_the_api() -> Catalog {
    let document = include_str!("../../../api/openapi.json");
    Catalog::read(&serde_json::from_str(document).unwrap()).unwrap()
}

/// A token for the whole workspace.
pub(crate) fn caller(scope: TokenScope) -> Caller {
    Caller {
        workspace_id: WorkspaceId::generate(),
        scope,
        reach: None,
        authorization: HeaderValue::from_static("Bearer ztl_pat_test"),
    }
}

/// A document with these routes and types, and `PageId`, `WorkspaceId`, `ParentRef` and
/// `AccessChangeConsent` as the API has them.
pub(crate) fn catalog(paths: &Value, types: &Value) -> Catalog {
    let real: Value = serde_json::from_str(include_str!("../../../api/openapi.json")).unwrap();
    let mut document = json!({
        "openapi": "3.1.0", "info": { "title": "t", "version": "1" }, "paths": paths,
        "components": { "schemas": types },
    });
    for name in [
        "PageId",
        "SpaceId",
        "WorkspaceId",
        "ParentRef",
        "AccessChangeConsent",
    ] {
        document["components"]["schemas"][name] = real["components"]["schemas"][name].clone();
    }
    Catalog::read(&serde_json::from_value(document).unwrap()).unwrap()
}

/// A route that a token with the scope `write` may change something with, for one page.
pub(crate) fn change(id: &str, parameters: &[Value], body: &str) -> Value {
    let path = |name: &str, of: &str| json!({ "in": "path", "name": name, "required": true, "schema": reference(of) });
    let mut all = vec![
        path("workspace_id", "WorkspaceId"),
        path("page_id", "PageId"),
    ];
    all.extend_from_slice(parameters);
    json!({
        "operationId": id, "tags": ["pages"], "summary": "Does something.",
        "x-audience": "member", "x-token": "write", "x-effect": "change",
        "parameters": all,
        "requestBody": { "required": true, "content": { "application/json": { "schema": reference(body) } } },
        "responses": { "204": { "description": "" } },
    })
}

pub(crate) fn reference(name: &str) -> Value {
    json!({ "$ref": format!("#/components/schemas/{name}") })
}

/// An object in which all of these are required.
pub(crate) fn object(properties: &Value) -> Value {
    let names: Vec<_> = properties.as_object().unwrap().keys().collect();
    json!({ "type": "object", "properties": properties, "required": names })
}

/// One request that the API got.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Got {
    /// Method and address.
    pub(crate) route: String,
    pub(crate) headers: HeaderMap,
    pub(crate) address: Option<SocketAddr>,
    /// The tool that made it, and its line in the list of what programs changed.
    pub(crate) by: Option<(String, TokenActivityId)>,
    /// `null` for none.
    pub(crate) body: Value,
}

/// What becomes of a request before the API does what it always does.
#[derive(Debug, Clone)]
pub(crate) enum First {
    Answers(u16, Value),
    /// It has no answer for as long as anybody waits.
    Hangs,
}

/// Answers what it was told to, and `204` to everything else.
#[derive(Debug, Clone, Default)]
pub(crate) struct FakeApi {
    answers: HashMap<String, (u16, Value)>,
    /// What comes first, one for each request, whatever it asks.
    first: Arc<Mutex<VecDeque<First>>>,
    got: Arc<Mutex<Vec<Got>>>,
    /// Cancelled when the server that it stands for stops.
    pub(crate) stopping: CancellationToken,
}

impl FakeApi {
    pub(crate) fn answers(mut self, route: impl Into<String>, status: u16, body: Value) -> Self {
        self.answers.insert(route.into(), (status, body));
        self
    }

    pub(crate) fn first(self, first: impl IntoIterator<Item = First>) -> Self {
        self.first.lock().unwrap().extend(first);
        self
    }

    pub(crate) fn router(&self) -> Router {
        let fake = self.clone();
        Router::new().fallback(move |request: Request| async move { fake.answer(request).await })
    }

    async fn answer(self, request: Request) -> Response {
        let (parts, body) = request.into_parts();
        let route = format!("{} {}", parts.method, parts.uri);
        let body = to_bytes(body, usize::MAX).await.unwrap();
        self.got.lock().unwrap().push(Got {
            route: route.clone(),
            headers: parts.headers,
            address: parts
                .extensions
                .get::<ConnectInfo<SocketAddr>>()
                .map(|it| it.0),
            by: parts
                .extensions
                .get::<ToolCall>()
                .map(|by| (by.tool().to_owned(), by.line())),
            body: serde_json::from_slice(&body).unwrap_or_default(),
        });
        let first = self.first.lock().unwrap().pop_front();
        let answer = match &first {
            Some(First::Answers(status, body)) => Some((*status, body)),
            Some(First::Hangs) => std::future::pending().await,
            None => self
                .answers
                .get(&route)
                .map(|(status, body)| (*status, body)),
        };
        match answer {
            None => StatusCode::NO_CONTENT.into_response(),
            // Something that is no JSON.
            Some((status, Value::Null)) => {
                (StatusCode::from_u16(status).unwrap(), "<html>").into_response()
            }
            Some((status, body)) => {
                let headers = [("retry-after", "7")];
                (
                    StatusCode::from_u16(status).unwrap(),
                    headers,
                    Json(body.clone()),
                )
                    .into_response()
            }
        }
    }

    pub(crate) fn got(&self) -> Vec<Got> {
        self.got.lock().unwrap().clone()
    }
}

/// Runs a tool as `caller`, and gives back what it answers.
pub(crate) async fn run(
    tools: &Tools,
    (name, arguments): (&str, Value),
    caller: &Caller,
    fake: &FakeApi,
) -> Result<Value, Failure> {
    let (outer, ()) = axum::http::Request::new(()).into_parts();
    run_from(tools, (name, arguments), caller, fake, &outer).await
}

pub(crate) async fn run_from(
    tools: &Tools,
    (name, arguments): (&str, Value),
    caller: &Caller,
    fake: &FakeApi,
    outer: &Parts,
) -> Result<Value, Failure> {
    let router = fake.router();
    let api = Api {
        router: &router,
        caller,
        outer,
        stopping: &fake.stopping,
    };
    let Value::Object(arguments) = arguments else {
        panic!("arguments are an object");
    };
    let answer = tools.find(name).unwrap().run(arguments, &api).await;
    answer.map(Reply::into_value)
}
