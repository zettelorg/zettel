//! `/api/admin`: the accounts on this server.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{
    AdminUser, AuditEntryId, AuditPage, CopyableLink, ResetToken, SecretUrl, UpdateUser, UserId,
};
use zettel_db::{ResetIssuer, SecretHash};

use crate::app_error::AppError;
use crate::auth::{AsInstanceAdmin, random_bytes};
use crate::error::Refusals;
use crate::http::{Before, Body, PathParams, Query};
use crate::{ApiError, AppState};

#[derive(Debug, Deserialize)]
pub(crate) struct UserPath {
    pub(crate) user_id: UserId,
}

/// Every account on this server, by name.
#[utoipa::path(
    get,
    path = "/api/admin/users",
    tag = "admin",
    extensions(("x-audience" = json!("instance_admin")), ("x-token" = json!("none"))),
    responses(
        (status = 200, description = "The accounts", body = [AdminUser]),
        Refusals,
    )
)]
pub(crate) async fn list_accounts(
    State(state): State<AppState>,
    AsInstanceAdmin(admin): AsInstanceAdmin,
) -> Result<Json<Vec<AdminUser>>, AppError> {
    Ok(Json(state.db().users(&admin).await?))
}

/// Disables or enables an account, or changes whether it is an admin.
///
/// Neither a role that ends nor a disabled account disconnects it from its
/// sign-in provider: after a break-in, only a password reset does, or the person.
/// Disabling signs it out everywhere and stops its API tokens. A change of the
/// role also takes back what the provider's group gave, until the next sign-in
/// there, or for a few minutes if the server asks the provider again. `last_admin`: no enabled admin would be left, not counting those who are
/// one only through the provider. `conflict`: nobody can disable themselves or
/// make themselves an admin.
#[utoipa::path(
    patch,
    path = "/api/admin/users/{user_id}",
    tag = "admin",
    extensions(
        ("x-audience" = json!("instance_admin")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("share")),
    ),
    params(
        ("user_id" = UserId, Path),
    ),
    request_body = UpdateUser,
    responses(
        (status = 200, description = "The changed account", body = AdminUser),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn change_account(
    State(state): State<AppState>,
    AsInstanceAdmin(admin): AsInstanceAdmin,
    PathParams(UserPath { user_id }): PathParams<UserPath>,
    Body(UpdateUser { change }): Body<UpdateUser>,
) -> Result<Json<AdminUser>, AppError> {
    let policy = state.config().password_sign_in;
    let changed = state.db().change_user(&admin, user_id, change, policy);
    Ok(Json(changed.await?))
}

/// Makes a link with which its holder sets a new password for the account.
///
/// Valid for 24 hours, and replaces an older one. Also for a disabled account,
/// which stays disabled when the link is used: give a hacked account its new
/// password first, and enable it after that.
#[utoipa::path(
    post,
    path = "/api/admin/users/{user_id}/reset-link",
    tag = "admin",
    extensions(
        ("x-audience" = json!("instance_admin")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("share")),
    ),
    params(
        ("user_id" = UserId, Path),
    ),
    responses(
        (status = 201, description = "The link, shown only now", body = CopyableLink),
        Refusals,
    )
)]
pub(crate) async fn create_reset_link(
    State(state): State<AppState>,
    AsInstanceAdmin(admin): AsInstanceAdmin,
    PathParams(UserPath { user_id }): PathParams<UserPath>,
) -> Result<(StatusCode, Json<CopyableLink>), AppError> {
    let token = ResetToken::from_bytes(&random_bytes()?);
    let by = ResetIssuer::Admin(&admin, user_id);
    let expires_at = state.db().create_reset(by, &SecretHash::of(&token)).await?;
    let path = format!("/reset#{}", token.expose());
    let link = CopyableLink {
        url: SecretUrl::new(state.config().public_url.link(&path)),
        expires_at,
    };
    Ok((StatusCode::CREATED, Json(link)))
}

/// What happened to accounts and workspaces on this server, newest first, 100
/// at a time.
#[utoipa::path(
    get,
    path = "/api/admin/audit",
    tag = "admin",
    extensions(("x-audience" = json!("instance_admin")), ("x-token" = json!("none"))),
    params(
        ("before" = Option<AuditEntryId>, Query, description = "The `next` of the page before this one; left out for the first page"),
    ),
    responses(
        (status = 200, description = "One page of the log", body = AuditPage),
        Refusals,
    )
)]
pub(crate) async fn list_instance_audit(
    State(state): State<AppState>,
    AsInstanceAdmin(admin): AsInstanceAdmin,
    Query(Before { before }): Query<Before>,
) -> Result<Json<AuditPage>, AppError> {
    Ok(Json(state.db().instance_audit(&admin, before).await?))
}
