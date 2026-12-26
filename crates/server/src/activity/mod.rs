//! What programs do, for whoever made their tokens, whichever way they come: a line before each change
//! (`begin`), what became of it (`follow`), and how much they read (`reads.rs`).

mod reads;

use std::sync::{Arc, OnceLock};

use axum::Json;
use axum::body::{Body, to_bytes};
use axum::extract::{FromRequestParts as _, MatchedPath, RawPathParams, Request, State};
use axum::http::header;
use axum::http::request::Parts;
use axum::middleware::Next;
use axum::response::Response;
use serde_json::Value;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;
use zettel_api::{ApiErrorCode, TokenActivityId, TokenActivityPage, TokenReads, WorkspaceId};
use zettel_db::Scope;
use zettel_ops::{Effect, Operation};

use crate::AppState;
use crate::app_error::AppError;
use crate::auth::{AnyMemberSession, Scoped};
use crate::error::Refusals;
use crate::http::{Before, Query};
use crate::openapi::operation;

pub(crate) use reads::ReadCounts;
pub use reads::keep_token_reads;

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_token_activity))
        .routes(routes!(list_token_reads))
}

/// What a program was let in for. The extractor that lets it in is the only one who knows, and the answer
/// is only seen outside, so this is what they pass each other.
#[derive(Debug, Clone, Default)]
struct Noted(Arc<OnceLock<(Scope, &'static Operation)>>);

/// Writes down that a program is about to change something, and gives back its scope with that line. Without
/// the line it must not get any further. Whoever is no program, or only reads, passes.
pub(crate) async fn begin(
    scope: Scope,
    parts: &mut Parts,
    state: &AppState,
) -> Result<Scope, AppError> {
    if scope.token().is_none() {
        return Ok(scope);
    }
    let route = parts.extensions.get::<MatchedPath>().cloned();
    let route = route.as_ref().map_or("", MatchedPath::as_str);
    let Some(operation) = operation(&parts.method, route)? else {
        let error = anyhow::anyhow!("{} {route} is not in the document", parts.method);
        return Err(AppError::Internal(error));
    };
    let scope = if operation.effect == Effect::Read {
        scope
    } else {
        let subject = subject(parts, state).await;
        let id = operation.id.as_str();
        state.db().begin_activity(scope, id, subject).await?
    };
    if let Some(Noted(noted)) = parts.extensions.get() {
        // Nobody else fills it. If somebody did, theirs would be the same.
        let _ = noted.set((scope.clone(), operation));
    }
    Ok(scope)
}

/// The most specific id in the path. The workspace says nothing: everything is in it.
async fn subject(parts: &mut Parts, state: &AppState) -> Option<Uuid> {
    let params = RawPathParams::from_request_parts(parts, state).await.ok()?;
    let ids = params
        .iter()
        .filter(|(name, _)| name.ends_with("_id") && *name != "workspace_id");
    Uuid::parse_str(ids.last()?.1).ok()
}

/// Notes what became of it. A request that is given up half way never gets here, and then nobody knows.
pub(crate) async fn follow(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    if !request.headers().contains_key(header::AUTHORIZATION) {
        return next.run(request).await;
    }
    let noted = Noted::default();
    request.extensions_mut().insert(noted.clone());
    let response = next.run(request).await;
    let Some((scope, operation)) = noted.0.get() else {
        return response;
    };
    let outcome = outcome(&response);
    if outcome == Some(Ok(())) {
        state.read_counts().add(scope, operation);
    }
    match (scope.activity(), outcome) {
        (None, _) | (_, None) => response,
        (Some(line), Some(Ok(()))) => {
            let (response, subject) = with_its_id(response).await;
            state.db().end_activity(line, Ok(()), subject);
            response
        }
        (Some(line), Some(Err(code))) => {
            state.db().end_activity(line, Err(code), None);
            response
        }
    }
}

/// What became of a request, or `None` if nobody knows. Every error of the API brings its code along, and
/// one of them says that the server does not know either.
fn outcome(response: &Response) -> Option<Result<(), ApiErrorCode>> {
    if response.status().is_success() {
        return Some(Ok(()));
    }
    let code = *response.extensions().get::<ApiErrorCode>()?;
    (code != ApiErrorCode::OutcomeUnknown).then_some(Err(code))
}

/// The answer, and the id of what it is about: its own, or for a page the one in its node.
async fn with_its_id(response: Response) -> (Response, Option<Uuid>) {
    let (parts, body) = response.into_parts();
    // It is in memory already: whatever changes something answers with JSON, or nothing.
    let Ok(body) = to_bytes(body, usize::MAX).await else {
        tracing::error!("the answer to a change broke off");
        return (Response::from_parts(parts, Body::empty()), None);
    };
    let json: Value = serde_json::from_slice(&body).unwrap_or_default();
    let id = ["/id", "/node/id"]
        .into_iter()
        .find_map(|path| json.pointer(path)?.as_str()?.parse().ok());
    (Response::from_parts(parts, body.into()), id)
}

/// What the caller's own API tokens changed in this workspace, newest first, 100 at a time.
///
/// Also what they tried and were refused. Nobody sees the entries of somebody else. They are kept for 90
/// days.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/token-activity",
    tag = "tokens",
    extensions(("x-audience" = json!("member")), ("x-token" = json!("none"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("before" = Option<TokenActivityId>, Query, description = "The `next` of the page before this one; left out for the first page"),
    ),
    responses(
        (status = 200, description = "One page of the entries", body = TokenActivityPage),
        Refusals,
    )
)]
pub(crate) async fn list_token_activity(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<AnyMemberSession>,
    Query(Before { before }): Query<Before<TokenActivityId>>,
) -> Result<Json<TokenActivityPage>, AppError> {
    Ok(Json(state.db().token_activity(&scope, before).await?))
}

/// How much the caller's own API tokens read in this workspace on each of the last 90 days, the latest first.
///
/// Only the text of pages, files and searches are counted, and not what they were. The newest numbers can be
/// some seconds old.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/token-reads",
    tag = "tokens",
    extensions(("x-audience" = json!("member")), ("x-token" = json!("none"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    responses(
        (status = 200, description = "One line for each token and day", body = [TokenReads]),
        Refusals,
    )
)]
pub(crate) async fn list_token_reads(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<AnyMemberSession>,
) -> Result<Json<Vec<TokenReads>>, AppError> {
    Ok(Json(state.db().token_reads(&scope).await?))
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;
    use axum::response::IntoResponse;

    use super::*;
    use crate::ApiError;

    #[test]
    fn what_nobody_knows_is_not_called_refused() {
        let of = |response: Response| outcome(&response);
        let error = |code| of(ApiError::new(code, "x").into_response());
        assert_eq!(of(StatusCode::NO_CONTENT.into_response()), Some(Ok(())));
        let conflict = ApiErrorCode::Conflict;
        assert_eq!(error(conflict), Some(Err(conflict)));
        assert_eq!(error(ApiErrorCode::OutcomeUnknown), None);
        // Whatever does not come from the API.
        assert_eq!(of(StatusCode::BAD_GATEWAY.into_response()), None);
    }
}
