//! What programs do, for whoever made their tokens, whichever way they come: a line before each change
//! (`begin`), what became of it (`follow`), and how much they read (`reads.rs`).

mod reads;

use std::sync::{Arc, OnceLock};

use axum::Json;
use axum::extract::{FromRequestParts as _, MatchedPath, RawPathParams, Request, State};
use axum::http::header;
use axum::http::request::Parts;
use axum::middleware::Next;
use axum::response::Response;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;
use zettel_api::{ApiErrorCode, TokenActivityId, TokenActivityPage, TokenReads, WorkspaceId};
use zettel_db::{Intent, Scope};
use zettel_ops::{Effect, Operation};
use zettel_tools::Approval;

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
        // Two tools can be the same route, and one of them does more.
        let approval = parts.extensions.get::<Approval>();
        let name = approval.map_or(operation.id.as_str(), Approval::tool);
        let intent = match approval {
            Some(approval) if approval.is_question() => Intent::ToAsk,
            Some(_) | None => Intent::ToChange,
        };
        let db = state.db();
        db.begin_activity(scope, name, subject, intent).await?
    };
    if let Some(Noted(noted)) = parts.extensions.get() {
        // Nobody else fills it. If somebody did, theirs would be the same.
        let _ = noted.set((scope.clone(), operation));
    }
    Ok(scope)
}

/// Writes down that a program was not let in for a change: its token or the role of its owner does not
/// allow it, or it tried too often. Whoever only wanted to read has no line, as when they are let in.
pub(crate) async fn refused(
    scope: &Scope,
    parts: &mut Parts,
    state: &AppState,
    code: ApiErrorCode,
) {
    if scope.token().is_none() {
        return;
    }
    let route = parts.extensions.get::<MatchedPath>().cloned();
    let route = route.as_ref().map_or("", MatchedPath::as_str);
    let Ok(Some(operation)) = operation(&parts.method, route) else {
        return;
    };
    if operation.effect == Effect::Read {
        return;
    }
    let subject = subject(parts, state).await;
    // By the name the program used, as for a change that it was let in for.
    let approval = parts.extensions.get::<Approval>();
    let name = approval.map_or(operation.id.as_str(), Approval::tool);
    state.db().count_refusal(scope, name, subject, code);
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
    let approval = request.extensions().get::<Approval>().cloned();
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
    let is_rehearsal = approval.is_some_and(|approval| approval.missing().is_some());
    match (scope.activity(), outcome) {
        // The program has only found out what the change would do.
        (Some(line), _) if is_rehearsal => {
            state.db().forget_activity(line);
            if let Some(token) = scope.token() {
                state.limits().was_a_rehearsal(token);
            }
        }
        // The same request a second time, which changed nothing. The first one has its line.
        (Some(line), Some(Err(ApiErrorCode::AlreadyDone))) => state.db().forget_activity(line),
        (Some(line), Some(outcome)) => state.db().end_activity(line, outcome),
        (Some(_), None) | (None, _) => {}
    }
    response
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
