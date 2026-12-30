//! The document of the API, callers, and an API that only writes down what it is asked.

use std::sync::{Arc, Mutex};

use axum::extract::Request;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse as _, Response};
use axum::{Json, Router};
use serde_json::{Value, json};
use zettel_api::{TokenScope, WorkspaceId};
use zettel_ops::{Catalog, NOT_BUILT, NOT_BUILT_YET};
use zettel_tools::{Api, Approval, Caller, Failure, Tools};

use crate::finder::Finder;
use crate::options::Shown;

/// The document as it is committed, which `check:gen` holds to the routes.
pub(crate) fn catalog_of_the_api() -> Catalog {
    let document = include_str!("../../../api/openapi.json");
    Catalog::read(&serde_json::from_str(document).unwrap()).unwrap()
}

/// The same once every route is built. The tools that are yet to come keep the rules and fit the lists before
/// anybody writes them: what this crate does about a tool is tried with both.
pub(crate) fn catalog_once_all_is_built() -> Catalog {
    let document = include_str!("../../../api/openapi.json");
    let mut document: Value = serde_json::from_str(document).unwrap();
    let paths = document["paths"].as_object_mut().unwrap();
    let routes = paths.values_mut().filter_map(Value::as_object_mut);
    for route in routes.flat_map(|methods| methods.values_mut()) {
        let Some(route) = route.as_object_mut() else {
            continue;
        };
        if route.remove(NOT_BUILT).is_none() {
            continue;
        }
        // The sentence that the server writes from the mark goes with it, as it will.
        let said = route["description"].as_str().unwrap();
        let written = said.strip_prefix(NOT_BUILT_YET).unwrap().trim_start();
        route["description"] = written.into();
    }
    Catalog::read(&serde_json::from_value(document).unwrap()).unwrap()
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

/// What every change does that this API is asked for.
pub(crate) const LINE: &str = "Read by 4 people: Family";

/// Answers `204` to everything, and makes no change without the right line.
#[derive(Debug, Clone, Default)]
pub(crate) struct FakeApi {
    /// Method and address of each request.
    got: Arc<Mutex<Vec<String>>>,
}

impl FakeApi {
    pub(crate) fn router(&self) -> Router {
        let fake = self.clone();
        Router::new().fallback(move |request: Request| async move { fake.answer(&request) })
    }

    fn answer(&self, request: &Request) -> Response {
        if let Some(approval) = request.extensions().get::<Approval>()
            && !approval.covers(LINE.to_owned())
        {
            let refusal = json!({ "code": "conflict", "message": "not approved", "field": null });
            return (StatusCode::CONFLICT, Json(refusal)).into_response();
        }
        let route = format!("{} {}", request.method(), request.uri());
        self.got.lock().unwrap().push(route);
        StatusCode::NO_CONTENT.into_response()
    }

    pub(crate) fn got(&self) -> Vec<String> {
        self.got.lock().unwrap().clone()
    }
}

/// Runs one of the tools that reach the others for a caller with the usual list, and gives back what it
/// answers.
pub(crate) async fn run(
    tools: &Tools,
    call: (&str, Value),
    caller: &Caller,
    fake: &FakeApi,
) -> Result<Value, Failure> {
    run_with(Shown::Core, tools, call, caller, fake).await
}

/// The same for a caller with this list.
pub(crate) async fn run_with(
    shown: Shown,
    tools: &Tools,
    (name, arguments): (&str, Value),
    caller: &Caller,
    fake: &FakeApi,
) -> Result<Value, Failure> {
    let (outer, ()) = axum::http::Request::new(()).into_parts();
    let router = fake.router();
    let api = Api {
        router: &router,
        caller,
        outer: &outer,
    };
    let Value::Object(arguments) = arguments else {
        panic!("arguments are an object");
    };
    let finder = Finder::named(name).unwrap();
    let answer = finder.run(arguments, (tools, shown), &api).await?;
    let written: Vec<_> = answer.written().collect();
    Ok(serde_json::from_slice(&written.concat()).unwrap())
}
