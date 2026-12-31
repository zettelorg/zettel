//! API tokens.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{
    ApiTokenId, ApiTokenList, ApiTokenSecret, CreatedApiToken, CurrentToken, NewApiToken,
    WorkspaceId,
};
use zettel_db::Refusal;

use crate::AppState;
use crate::app_error::AppError;
use crate::auth::{AnyMemberSession, CurrentProgram, FullMemberSession, Scoped, random_bytes};
use crate::error::Refusals;
use crate::http::{Body, PathParams};

#[derive(Debug, Deserialize)]
pub(crate) struct TokenPath {
    pub(crate) token_id: ApiTokenId,
}

/// The caller's own API tokens for this workspace, newest first.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/tokens",
    tag = "tokens",
    extensions(("x-audience" = json!("member")), ("x-token" = json!("none"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    responses(
        (status = 200, description = "The tokens, without their secrets", body = ApiTokenList),
        Refusals,
    )
)]
pub(crate) async fn list_tokens(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<AnyMemberSession>,
) -> Result<Json<ApiTokenList>, AppError> {
    Ok(Json(state.db().api_tokens(&scope).await?.into()))
}

/// The API token of this request, with its workspace and whose it is.
///
/// For a program that wants to know what it may do. `forbidden`: a person at a browser has none.
#[utoipa::path(
    get,
    path = "/api/token",
    tag = "tokens",
    extensions(
        ("x-audience" = json!("token")),
        ("x-token" = json!("read")),
        ("x-in-space" = json!(true)),
        ("x-mcp" = json!("core")),
    ),
    responses(
        (status = 200, description = "The token, without its secret", body = CurrentToken),
        Refusals,
    )
)]
pub(crate) async fn get_token(
    State(state): State<AppState>,
    CurrentProgram(program): CurrentProgram,
) -> Result<Json<CurrentToken>, AppError> {
    Ok(Json(state.db().current_token(&program).await?))
}

/// Makes an API token: access to this workspace for a program, in the caller's
/// name.
///
/// It goes to one space or to the whole workspace, which cannot be changed
/// later. `forbidden`: the `admin` scope needs an admin. `bad_request` about
/// `reach`: a token for one space reads or writes and does no more.
/// `not_found`: the caller cannot open that space.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/tokens",
    tag = "tokens",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("share")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    request_body = NewApiToken,
    responses(
        (status = 201, description = "The token, and its secret, shown only now", body = CreatedApiToken),
        Refusals,
    )
)]
pub(crate) async fn create_token(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    Body(new): Body<NewApiToken>,
) -> Result<(StatusCode, Json<CreatedApiToken>), AppError> {
    if !new.reach.fits(new.scope) {
        return Err(AppError::BadRequest {
            message: Refusal::WRONG_REACH.message.to_owned(),
            field: Some("reach".to_owned()),
        });
    }
    let secret = ApiTokenSecret::from_bytes(&random_bytes()?);
    let token = state.db().create_api_token(&scope, &new, &secret).await?;
    Ok((StatusCode::CREATED, Json(CreatedApiToken { token, secret })))
}

/// Revokes one of the caller's own API tokens.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/tokens/{token_id}",
    tag = "tokens",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("share")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("token_id" = ApiTokenId, Path),
    ),
    responses(
        (status = 204, description = "The token no longer works"),
        Refusals,
    )
)]
pub(crate) async fn revoke_token(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<AnyMemberSession>,
    PathParams(TokenPath { token_id }): PathParams<TokenPath>,
) -> Result<StatusCode, AppError> {
    state.db().revoke_api_token(&scope, token_id).await?;
    Ok(StatusCode::NO_CONTENT)
}
