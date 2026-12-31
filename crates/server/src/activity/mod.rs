//! What programs do, for whoever made their tokens, whichever way they come: a line before each change
//! (`begin`), with the pages that its body names (`pages.rs`), what became of it (`follow`), and how much they read
//! (`reads.rs`).

mod pages;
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
use zettel_api::{
    ApiErrorCode, IdText, PartOf, TokenActivityId, TokenActivityPage, TokenReadsList, WorkspaceId,
};
use zettel_db::{Principal, Scope};
use zettel_mcp::Wanted;
use zettel_ops::{Effect, Operation};
use zettel_tools::ToolCall;

use crate::AppState;
use crate::app_error::AppError;
use crate::auth::{AnyMemberSession, Scoped};
use crate::error::Refusals;
use crate::http::Query;
use crate::openapi::operation;

pub(crate) use pages::name_pages;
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
        let call = parts.extensions.get::<ToolCall>();
        let line = call.map_or_else(TokenActivityId::generate, ToolCall::line);
        let db = state.db();
        db.begin_activity(scope, line, operation.id.as_str(), subject)
            .await?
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
    let db = state.db();
    db.count_refusal(scope, operation.id.as_str(), subject, code);
}

/// Writes down that an AI client wanted a change by a tool that does not make it: one that its person has a say about under
/// its own name. No route was asked, so [`refused`] has not heard of it.
pub(crate) async fn turned_away(
    state: &AppState,
    (program, workspace): (&Principal, WorkspaceId),
    wanted: &Wanted,
) {
    let scope = match state.db().enter(program, workspace).await {
        Ok(scope) => scope,
        // Nothing was changed, so the answer is right without the line.
        Err(error) => {
            let error = anyhow::Error::from(error);
            return tracing::warn!(?error, "a refused call is not written down");
        }
    };
    let subject = wanted.subject.as_deref();
    let subject = subject.and_then(|subject| IdText::Id.read(subject));
    let code = ApiErrorCode::BadRequest;
    let db = state.db();
    db.count_refusal(&scope, &wanted.operation, subject, code);
}

/// The most specific id in the path. The workspace says nothing: everything is in it.
async fn subject(parts: &mut Parts, state: &AppState) -> Option<Uuid> {
    let params = RawPathParams::from_request_parts(parts, state).await.ok()?;
    let ids = params
        .iter()
        .filter(|(name, _)| name.ends_with("_id") && *name != "workspace_id");
    // As the handler reads it: `PathParams`.
    IdText::Id.read(ids.last()?.1)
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
    let call = request.extensions().get::<ToolCall>().cloned();
    let noted = Noted::default();
    request.extensions_mut().insert(noted.clone());
    let response = next.run(request).await;
    let Some((scope, operation)) = noted.0.get() else {
        return response;
    };
    let outcome = outcome(&response);
    if outcome == Some(Ok(())) && call.is_none_or(|call| call.takes_count()) {
        state.read_counts().add(scope, operation);
    }
    match (scope.activity(), outcome) {
        // The same request a second time, which changed nothing. The one that made the change has its line, and that is
        // this one if both are tries of one call.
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

/// What the caller's own API tokens changed in this workspace, newest first.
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
        PartOf<TokenActivityPage>,
    ),
    responses(
        (status = 200, description = "One page of the entries", body = TokenActivityPage),
        Refusals,
    )
)]
pub(crate) async fn list_token_activity(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<AnyMemberSession>,
    Query(part): Query<PartOf<TokenActivityPage>>,
) -> Result<Json<TokenActivityPage>, AppError> {
    Ok(Json(state.db().token_activity(&scope, part).await?))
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
        (status = 200, description = "One line for each token and day", body = TokenReadsList),
        Refusals,
    )
)]
pub(crate) async fn list_token_reads(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<AnyMemberSession>,
) -> Result<Json<TokenReadsList>, AppError> {
    Ok(Json(state.db().token_reads(&scope).await?.into()))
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
