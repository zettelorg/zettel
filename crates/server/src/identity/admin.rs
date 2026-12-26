//! `/api/admin`: the accounts on this server.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{AdminUser, AuditEntryId, AuditPage, CopyableLink, UpdateUser, UserId};

use crate::app_error::AppError;
use crate::auth::AsInstanceAdmin;
use crate::error::Refusals;
use crate::http::{Before, Body, PathParams, Query};
use crate::stub::not_built;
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
pub(crate) async fn users(
    State(_state): State<AppState>,
    AsInstanceAdmin(_admin): AsInstanceAdmin,
) -> Result<Json<Vec<AdminUser>>, AppError> {
    Err(not_built())
}

/// Disables or enables an account, or changes whether it is an admin.
///
/// Disabling signs it out everywhere and stops its API tokens. A change of the
/// role also takes back what the provider's group gave, until the next sign-in
/// there. `last_admin`: no enabled admin would be left, not counting those who are
/// one only through the provider. `conflict`: nobody can disable themselves or
/// make themselves an admin.
#[utoipa::path(
    patch,
    path = "/api/admin/users/{user_id}",
    tag = "admin",
    extensions(("x-audience" = json!("instance_admin")), ("x-token" = json!("none"))),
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
pub(crate) async fn change_user(
    State(_state): State<AppState>,
    AsInstanceAdmin(_admin): AsInstanceAdmin,
    PathParams(UserPath { user_id: _user_id }): PathParams<UserPath>,
    Body(_body): Body<UpdateUser>,
) -> Result<Json<AdminUser>, AppError> {
    Err(not_built())
}

/// Makes a link with which its holder sets a new password for the account.
///
/// Valid for 24 hours, and replaces an older one. `conflict`: the account is
/// disabled.
#[utoipa::path(
    post,
    path = "/api/admin/users/{user_id}/reset-link",
    tag = "admin",
    extensions(("x-audience" = json!("instance_admin")), ("x-token" = json!("none"))),
    params(
        ("user_id" = UserId, Path),
    ),
    responses(
        (status = 201, description = "The link, shown only now", body = CopyableLink),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn create_reset_link(
    State(_state): State<AppState>,
    AsInstanceAdmin(_admin): AsInstanceAdmin,
    PathParams(UserPath { user_id: _user_id }): PathParams<UserPath>,
) -> Result<(StatusCode, Json<CopyableLink>), AppError> {
    Err(not_built())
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
pub(crate) async fn instance_audit(
    State(_state): State<AppState>,
    AsInstanceAdmin(_admin): AsInstanceAdmin,
    Query(Before { before: _before }): Query<Before>,
) -> Result<Json<AuditPage>, AppError> {
    Err(not_built())
}
