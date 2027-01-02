//! The assistant of a workspace: what its admins choose, what each member agrees to, and which spaces are open.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{
    AiAgreement, AiAgreementInput, AiOff, AiOffer, AiSettings, AiSettingsInput, AiStanding, Space,
    SpaceAssistantInput, SpaceId, WorkspaceId,
};
use zettel_db::assistant::AssistantFor;

use super::connections::destination;
use super::way::on;
use crate::app_error::AppError;
use crate::auth::{FullMemberSession, Scoped, WorkspaceAdminSession};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::spaces::SpacePath;
use crate::{Ai, ApiError, AppState};

/// Whether the workspace has the assistant, where its text goes, and whether the caller has agreed to that.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/assistant",
    tag = "assistant",
    extensions(("x-audience" = json!("full_member")), ("x-token" = json!("none"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    responses(
        (status = 200, description = "The assistant, for the caller", body = AiStanding),
        Refusals,
    )
)]
pub(crate) async fn get_assistant(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
) -> Result<Json<AiStanding>, AppError> {
    if state.config().ai == Ai::Off {
        let why = AiOff::OnServer;
        return Ok(Json(AiStanding::Off { why }));
    }
    let (used, agreement) = match state.db().assistant_for(&scope).await? {
        // The gate lets no guest in, so nobody is told this of themselves.
        AssistantFor::Off | AssistantFor::NotForGuests => {
            let why = match state.db().is_assistant_offered(&scope).await? {
                true => AiOff::NotChosen,
                false => AiOff::NotOffered,
            };
            return Ok(Json(AiStanding::Off { why }));
        }
        AssistantFor::NotAgreed { used } => (used, AiAgreement::Missing),
        AssistantFor::Agreed { used, at } => (used, AiAgreement::Given { at }),
    };
    Ok(Json(AiStanding::On {
        model: used.choice.model,
        destination: destination(used.origin),
        agreement,
    }))
}

/// Agrees that what the caller asks, and what the assistant reads for it, goes to the provider.
///
/// `conflict`: the assistant is off, or goes to another address than the one the caller was shown.
#[utoipa::path(
    put,
    path = "/api/workspaces/{workspace_id}/assistant/agreement",
    tag = "assistant",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("change")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    request_body = AiAgreementInput,
    responses(
        (status = 204, description = "The caller has agreed"),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn confirm_assistant(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    Body(AiAgreementInput { origin }): Body<AiAgreementInput>,
) -> Result<StatusCode, AppError> {
    on(&state)?;
    state.db().agree_to_ai(&scope, &origin).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Takes the caller's agreement back, for every address that they have agreed to in this workspace.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/assistant/agreement",
    tag = "assistant",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("destroy")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    responses(
        (status = 204, description = "Nothing of the caller is sent"),
        Refusals,
    )
)]
pub(crate) async fn drop_assistant_agreement(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
) -> Result<StatusCode, AppError> {
    state.db().withdraw_from_ai(&scope).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// What the workspace uses, and what the admins of the server let it choose from.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/assistant/settings",
    tag = "assistant",
    extensions(("x-audience" = json!("workspace_admin")), ("x-token" = json!("none"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    responses(
        (status = 200, description = "The settings", body = AiSettings),
        Refusals,
    )
)]
pub(crate) async fn get_assistant_settings(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<WorkspaceAdminSession>,
) -> Result<Json<AiSettings>, AppError> {
    let offers = state.db().offered_ai_connections(&scope).await?;
    let used = state.db().assistant(&scope).await?;
    Ok(Json(AiSettings {
        choice: used.map(|used| used.choice),
        offers: (offers.into_iter())
            .map(|offer| AiOffer {
                connection_id: offer.id,
                name: offer.name,
                destination: destination(offer.origin),
                models: offer.models,
                person_daily_tokens: offer.person_daily_tokens,
                workspace_daily_tokens: offer.workspace_daily_tokens,
            })
            .collect(),
    }))
}

/// Switches the assistant of the workspace on or off.
///
/// Nothing is sent by that: each member is asked first. Team spaces are open to it unless somebody has closed them, and
/// private ones are closed until their owners open them.
///
/// `not_found`: the workspace may not use this connection, or it does not have this model.
#[utoipa::path(
    put,
    path = "/api/workspaces/{workspace_id}/assistant/settings",
    tag = "assistant",
    extensions(
        ("x-audience" = json!("workspace_admin")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("change")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    request_body = AiSettingsInput,
    responses(
        (status = 204, description = "The assistant is as wanted"),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn set_assistant_settings(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<WorkspaceAdminSession>,
    Body(AiSettingsInput { choice }): Body<AiSettingsInput>,
) -> Result<StatusCode, AppError> {
    if choice.is_some() {
        on(&state)?;
    }
    let choice = choice.as_ref();
    state.db().choose_assistant(&scope, choice).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Opens a space to the assistant, or closes it, for everybody who can open the space.
///
/// The same decides whether a model that an admin of the server has chosen for search by meaning reads the pages of the space.
/// Nobody else is asked about that.
///
/// `conflict`: somebody else's private space. Only its owner decides about that.
#[utoipa::path(
    put,
    path = "/api/workspaces/{workspace_id}/spaces/{space_id}/assistant",
    tag = "assistant",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("none")),
        ("x-level" = json!("full")),
        ("x-effect" = json!("change")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("space_id" = SpaceId, Path),
    ),
    request_body = SpaceAssistantInput,
    responses(
        (status = 200, description = "The space", body = Space),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn set_space_assistant(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    PathParams(SpacePath { space_id }): PathParams<SpacePath>,
    Body(SpaceAssistantInput { assistant }): Body<SpaceAssistantInput>,
) -> Result<Json<Space>, AppError> {
    let changing = state.clone();
    let work = async move {
        let space = changing
            .db()
            .set_space_assistant(&scope, space_id, assistant);
        let space = space.await;
        // A model of somebody else reads what is open to the assistant. Also if nobody knows whether it was stored.
        if let Some(meaning) = changing.meaning() {
            meaning.look_again(scope.workspace_id());
        }
        space
    };
    Ok(Json(state.to_its_end(work).await??))
}
