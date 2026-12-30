//! `/api/admin/sso/scim`: whether the sign-in provider may say by itself who there is, for admins of the server.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{
    ApiErrorCode, CreatedScimSecret, DecideScimHeld, NewScimSecret, ScimSecret, ScimSettings,
};
use zettel_db::SecretHash;

use super::{BASE, follow};
use crate::app_error::AppError;
use crate::auth::{AsInstanceAdmin, random_bytes};
use crate::error::Refusals;
use crate::http::Body;
use crate::{ApiError, AppState};

/// The provider's name for itself. Without a provider there is no list.
fn issuer(state: &AppState) -> &str {
    state.sso().map_or("", |sso| sso.config().issuer.as_str())
}

/// Whether the sign-in provider may tell this server about people and groups by itself (SCIM), and what came of it.
#[utoipa::path(
    get,
    path = "/api/admin/sso/scim",
    tag = "admin",
    extensions(("x-audience" = json!("instance_admin")), ("x-token" = json!("none"))),
    responses(
        (status = 200, description = "Where it sends that, and what is on its list", body = ScimSettings),
        Refusals,
    )
)]
pub(crate) async fn get_scim_settings(
    State(state): State<AppState>,
    AsInstanceAdmin(admin): AsInstanceAdmin,
) -> Result<Json<ScimSettings>, AppError> {
    let access = state.db().scim_access(&admin, issuer(&state)).await?;
    let address = format!("{}{BASE}", state.config().public_url.origin());
    Ok(Json(ScimSettings { address, access }))
}

/// Makes the secret with which the sign-in provider may tell this server about people and groups by itself.
///
/// It is shown this one time. `before` says what becomes of the one that was good until now. The list of the provider
/// stays. `not_found`: this server has no sign-in provider.
#[utoipa::path(
    post,
    path = "/api/admin/sso/scim/secret",
    tag = "admin",
    extensions(
        ("x-audience" = json!("instance_admin")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("share")),
    ),
    request_body = NewScimSecret,
    responses(
        (status = 201, description = "The secret", body = CreatedScimSecret),
        Refusals,
        (status = 404, response = ApiError),
    )
)]
pub(crate) async fn create_scim_secret(
    State(state): State<AppState>,
    AsInstanceAdmin(admin): AsInstanceAdmin,
    Body(NewScimSecret { before }): Body<NewScimSecret>,
) -> Result<(StatusCode, Json<CreatedScimSecret>), AppError> {
    let Some(provider) = state.sso() else {
        // One for nobody would take the place of the one that a provider has, which is only turned off for a while.
        return Err(AppError::refused(
            ApiErrorCode::NotFound,
            "this server has no sign-in provider",
        ));
    };
    let secret = ScimSecret::from_bytes(&random_bytes()?);
    let hash = SecretHash::of(&secret);
    state
        .db()
        .make_scim_secret(&admin, &provider.config().issuer, (&hash, before))
        .await?;
    Ok((StatusCode::CREATED, Json(CreatedScimSecret { secret })))
}

/// Ends what the sign-in provider may tell this server by itself, and forgets its list.
///
/// Accounts stay as they are. Somebody whom the list had suspended is back when the provider lets them sign in. Succeeds
/// also when it was off.
#[utoipa::path(
    delete,
    path = "/api/admin/sso/scim",
    tag = "admin",
    extensions(
        ("x-audience" = json!("instance_admin")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("share")),
    ),
    responses(
        (status = 204, description = "It is off"),
        Refusals,
    )
)]
pub(crate) async fn remove_scim_access(
    State(state): State<AppState>,
    AsInstanceAdmin(admin): AsInstanceAdmin,
) -> Result<StatusCode, AppError> {
    state.db().turn_scim_off(&admin).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Says whether the provider's list is right about the people from whom it would take something, from too many at once.
///
/// `seen` is `held_seen` of what was shown. `conflict`: it would do something else by now, or nobody is held any more.
/// Then nothing is changed.
#[utoipa::path(
    post,
    path = "/api/admin/sso/scim/held",
    tag = "admin",
    extensions(
        ("x-audience" = json!("instance_admin")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("share")),
    ),
    request_body = DecideScimHeld,
    responses(
        (status = 204, description = "It is done"),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn answer_scim_held(
    State(state): State<AppState>,
    AsInstanceAdmin(admin): AsInstanceAdmin,
    Body(DecideScimHeld { decision, seen }): Body<DecideScimHeld>,
) -> Result<StatusCode, AppError> {
    let decided = (decision, seen.as_str());
    let db = state.db();
    db.decide_about_held(&admin, issuer(&state), decided)
        .await?;
    follow::soon(&state);
    Ok(StatusCode::NO_CONTENT)
}
