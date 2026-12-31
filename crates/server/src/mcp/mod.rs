//! The endpoint for AI clients, `/api/mcp`.
//!
//! It is around the application and not in it: a call of a tool goes through all of the application, with its
//! limits, its log and its checks, as if it had come from outside. What `zettel-mcp` cannot know is here: who
//! has which token, and what surrounds a request.

mod caller;

use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, FromRequest as _, Request, State};
use axum::http::{HeaderValue, header};
use axum::middleware::{Next, from_fn, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, any};
use axum::{Extension, Router};
use tokio_util::sync::CancellationToken;
use zettel_api::{ApiErrorCode, WorkspaceId};
use zettel_db::{Channel, Principal};
use zettel_mcp::{Options, TurnedAway};

use crate::app_error::AppError;
use crate::meta::VERSION;
use crate::openapi::catalog;
use crate::router::wrong_method;
use crate::{ApiError, AppState, activity, http};

pub(crate) const PATH: &str = "/api/mcp";

/// A call inside has 30 seconds, like every request. This is a little more, so that its answer arrives.
const TIME_LIMIT: Duration = Duration::from_secs(35);

/// And so does the answer of a change that has to be sent more than once.
const _: () = assert!(TIME_LIMIT.as_secs() > zettel_tools::MOST_TIME.as_secs());

/// `app` with the endpoint beside it. `app` has to be complete, with its layers.
pub(crate) fn around(app: Router, state: &AppState) -> Router {
    // This is the only place that says so, and nothing in a request can.
    let for_ai_clients = app.clone().layer(Extension(Channel::Mcp));
    let endpoint = match tools(for_ai_clients, state.shutdown()) {
        // The last one is the first that a request meets. It holds a turn of the account until the answer is
        // there, also for whatever its tools ask for inside.
        Ok(endpoint) => endpoint
            .route_layer(from_fn_with_state(state.clone(), let_in))
            .route_layer(from_fn_with_state(state.clone(), http::admit)),
        Err(problem) => {
            // The tests do not let this pass. If it happens all the same, the rest still works.
            tracing::error!(error = ?problem, "AI clients cannot connect");
            any(async || ApiError::internal())
        }
    };
    framed(endpoint.fallback(wrong_method)).fallback_service(app)
}

fn tools(app: Router, stopping: &CancellationToken) -> anyhow::Result<MethodRouter> {
    let stopping = stopping.clone();
    Ok(zettel_mcp::service(app, catalog()?, VERSION, stopping)?)
}

/// The layers of the application are inside, so the endpoint needs its own. It is no route of the assistant
/// of the server, which is told so here as everywhere.
fn framed(endpoint: MethodRouter) -> Router {
    let endpoint = Router::new().route(PATH, endpoint);
    let endpoint = endpoint.layer(from_fn(http::only_its_reads));
    http::framed(endpoint, TIME_LIMIT, http::frames::CLOSED)
}

/// Lets a request in that comes with a valid token, and with options that exist. A change that no route heard of, because
/// it was not to be made by the tool that was called, is written down here for the owner of the token.
async fn let_in(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let (program, workspace, mut request) = match admitted(&state, request).await {
        Ok(admitted) => admitted,
        Err(refusal) => return refused(refusal),
    };
    let turned_away = TurnedAway::default();
    request.extensions_mut().insert(turned_away.clone());
    let response = next.run(request).await;
    if let Some(wanted) = turned_away.wanted() {
        activity::turned_away(&state, (&program, workspace), wanted).await;
    }
    response
}

async fn admitted(
    state: &AppState,
    request: Request,
) -> Result<(Principal, WorkspaceId, Request), ApiError> {
    let (mut parts, body) = request.into_parts();
    if http::is_from_elsewhere(state.config().public_url.origin(), &parts.headers) {
        let message = "a page of another site sent this";
        return Err(ApiError::new(ApiErrorCode::CrossOrigin, message));
    }
    let (program, caller) = caller::caller(&parts, state).await?;
    let workspace = caller.workspace_id;
    let options = Options::read(parts.uri.query());
    let options = options.map_err(|problem| {
        let field = problem.option().to_owned();
        ApiError::bad_request(problem.to_string()).about(field)
    })?;
    parts.extensions.insert(caller);
    parts.extensions.insert(options);
    // What reads it next makes a tree of it, and has no limit but the length.
    let mut whole = Request::new(body);
    DefaultBodyLimit::max(http::BODY_LIMIT).apply(&mut whole);
    let bytes = Bytes::from_request(whole, state).await;
    let bytes = bytes.map_err(AppError::from)?;
    http::check_values(&bytes)?;
    let request = Request::from_parts(parts, Body::from(bytes));
    Ok((program, workspace, request))
}

/// Clients need the header to know that they have to send a token.
fn refused(refusal: ApiError) -> Response {
    let is_unauthenticated = refusal.code() == ApiErrorCode::Unauthenticated;
    let mut response = refusal.into_response();
    if is_unauthenticated {
        let how = HeaderValue::from_static("Bearer realm=\"zettel\"");
        response.headers_mut().insert(header::WWW_AUTHENTICATE, how);
    }
    response
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;
    use axum::http::StatusCode;
    use axum::routing::get;
    use serde_json::{Value, json};
    use tokio::time::Instant;
    use tower::ServiceExt as _;
    use zettel_api::{TokenPower, TokenScope};
    use zettel_db::Db;
    use zettel_test_support::unreachable_pool;
    use zettel_tools::Caller;

    use super::*;
    use crate::Config;

    /// The endpoint for somebody who has been let in already, before `app`.
    fn endpoint(app: Router) -> Router {
        let caller = Caller {
            workspace_id: WorkspaceId::generate(),
            power: TokenPower::OfScope(TokenScope::Read),
            reach: None,
            authorization: HeaderValue::from_static("Bearer x"),
        };
        framed(tools(app, &CancellationToken::new()).unwrap())
            .layer(Extension(caller))
            .layer(Extension(Options::default()))
    }

    /// A call of `list_groups`, what comes back, and after how many seconds.
    async fn call(app: Router) -> (StatusCode, Value, u64) {
        let params = json!({ "name": "list_groups", "arguments": {} });
        let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params });
        let request = Request::post(PATH)
            .header(header::HOST, "notes.example.org")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT, "application/json, text/event-stream");
        let began = Instant::now();
        let answer = app.oneshot(request.body(Body::from(call.to_string())).unwrap());
        let (parts, body) = answer.await.unwrap().into_parts();
        assert_eq!(parts.headers[header::CACHE_CONTROL], "no-store");
        assert!(parts.headers.contains_key("x-request-id"));
        let body = to_bytes(body, usize::MAX).await.unwrap();
        let body = serde_json::from_slice(&body).unwrap();
        (parts.status, body, began.elapsed().as_secs())
    }

    fn routes() -> Router {
        let route = "/api/workspaces/{workspace_id}/groups";
        Router::new().route(route, get(std::future::pending::<()>))
    }

    /// The application gives up first, so the model reads why.
    #[tokio::test(start_paused = true)]
    async fn a_route_that_hangs_is_answered_in_time() {
        let db = Db::from_pool(unreachable_pool().unwrap());
        let app = http::layers(routes(), AppState::new(db, Config::for_tests()));
        let (status, body, seconds) = call(endpoint(app)).await;
        assert_eq!((status.as_u16(), seconds), (200, 30));
        let result = &body["result"];
        assert_eq!(result["isError"], true);
        assert_eq!(result["structuredContent"]["code"], "unavailable");
    }

    #[tokio::test(start_paused = true)]
    async fn whatever_else_hangs_ends_a_little_later() {
        let (status, body, seconds) = call(endpoint(routes())).await;
        assert_eq!((status.as_u16(), seconds), (504, 35));
        assert_eq!(body["code"], "outcome_unknown");
    }

    /// `around` has an answer for the other case, which nobody would notice otherwise.
    #[test]
    fn every_route_of_today_can_be_a_tool() {
        assert!(tools(Router::new(), &CancellationToken::new()).is_ok());
    }
}
