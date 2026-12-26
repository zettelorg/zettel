//! The document of the API, callers, and an API that only writes down what it is asked.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::body::to_bytes;
use axum::extract::{ConnectInfo, Request};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse as _, Response};
use axum::{Json, Router};
use serde_json::{Value, json};
use zettel_api::{TokenScope, WorkspaceId};
use zettel_ops::Catalog;

use crate::api::Api;
use crate::failure::Failure;
use crate::finder::Finder;
use crate::reply::Reply;
use crate::tools::Tools;
use crate::{Approval, Caller};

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

/// Compares `now` with a file in `tests/`, so that a change to what models see is a change in a review. To
/// accept it: `ZETTEL_ACCEPT=1 cargo nextest run -p zettel-mcp`.
pub(crate) fn is_as_committed(file: &str, now: &str) {
    let path = format!("{}/tests/{file}", env!("CARGO_MANIFEST_DIR"));
    if std::env::var_os("ZETTEL_ACCEPT").is_some() {
        std::fs::write(&path, now).unwrap();
        return;
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    for (line, (now, before)) in now.lines().zip(committed.lines()).enumerate() {
        assert_eq!(now, before, "{file}, line {}", line + 1);
    }
    assert_eq!(now.len(), committed.len(), "{file} has lines more or less");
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
    /// `null` for none.
    pub(crate) body: Value,
}

/// What every change does that this API is asked for.
pub(crate) const LINE: &str = "Read by 4 people: Family";

/// Answers what it was told to, and `204` to everything else. It makes no change without the right line.
#[derive(Debug, Clone, Default)]
pub(crate) struct FakeApi {
    answers: HashMap<String, (u16, Value)>,
    got: Arc<Mutex<Vec<Got>>>,
}

impl FakeApi {
    pub(crate) fn answers(mut self, route: impl Into<String>, status: u16, body: Value) -> Self {
        self.answers.insert(route.into(), (status, body));
        self
    }

    pub(crate) fn router(&self) -> Router {
        let fake = self.clone();
        Router::new().fallback(move |request: Request| async move { fake.answer(request).await })
    }

    async fn answer(self, request: Request) -> Response {
        let (parts, body) = request.into_parts();
        let route = format!("{} {}", parts.method, parts.uri);
        if let Some(approval) = parts.extensions.get::<Approval>()
            && !approval.covers(LINE.to_owned())
        {
            let refusal = json!({ "code": "conflict", "message": "not approved", "field": null });
            return (StatusCode::CONFLICT, Json(refusal)).into_response();
        }
        let body = to_bytes(body, usize::MAX).await.unwrap();
        self.got.lock().unwrap().push(Got {
            route: route.clone(),
            headers: parts.headers,
            address: parts
                .extensions
                .get::<ConnectInfo<SocketAddr>>()
                .map(|it| it.0),
            body: serde_json::from_slice(&body).unwrap_or_default(),
        });
        match self.answers.get(&route) {
            None => StatusCode::NO_CONTENT.into_response(),
            // Something that is no JSON.
            Some((status, Value::Null)) => {
                (StatusCode::from_u16(*status).unwrap(), "<html>").into_response()
            }
            Some((status, body)) => {
                let headers = [("retry-after", "7")];
                (
                    StatusCode::from_u16(*status).unwrap(),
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
    };
    let Value::Object(arguments) = arguments else {
        panic!("arguments are an object");
    };
    let answer = match Finder::named(name) {
        Some(finder) => finder.run(arguments, tools, &api).await,
        None => tools.find(name).unwrap().run(arguments, &api).await,
    };
    answer.map(Reply::into_value)
}
