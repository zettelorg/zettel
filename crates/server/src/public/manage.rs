//! The public link of a page, for whoever has full access to it. A person at a browser: a program that shares a
//! page with everybody would be too much to agree to by one line.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use time::OffsetDateTime;
use zettel_api::{
    AccessLevel, CreatedPublicLink, PageId, PagePublicLink, PublicLink, PublicLinkSecret,
    PublicLinkSettings, SecretUrl, WorkspaceId,
};
use zettel_db::{Refusal, SecretHash};

use super::allowed;
use crate::app_error::AppError;
use crate::auth::{FullMemberSession, Scoped, random_bytes};
use crate::config::PublicLinks;
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::pages::PagePath;
use crate::{ApiError, AppState};

fn new_secret() -> Result<(PublicLinkSecret, SecretHash<PublicLinkSecret>), AppError> {
    let secret = PublicLinkSecret::from_bytes(&random_bytes()?);
    let hash = SecretHash::of(&secret);
    Ok((secret, hash))
}

/// The link with its address, which this is the only time to see. The secret is in the path, where servers see it:
/// a page that can be read without the UI, or listed by search engines one day, has to have an address of its own.
fn with_address(
    state: &AppState,
    link: PublicLink,
    secret: &PublicLinkSecret,
) -> CreatedPublicLink {
    let path = format!("/shared/{}", secret.expose());
    CreatedPublicLink {
        link,
        address: SecretUrl::new(state.config().public_url.link(&path)),
    }
}

fn require_on(state: &AppState) -> Result<(), AppError> {
    match state.config().public_links {
        PublicLinks::On => Ok(()),
        PublicLinks::Off => Err(Refusal::PUBLIC_LINKS_OFF.into()),
    }
}

/// A link that has ended before it begins would only look like one.
fn require_future(settings: PublicLinkSettings) -> Result<(), AppError> {
    let ends_at = settings.ends_at.map(OffsetDateTime::from);
    if ends_at.is_some_and(|at| at <= OffsetDateTime::now_utc()) {
        return Err(AppError::BadRequest {
            message: "this moment has passed".to_owned(),
            field: Some("ends_at".to_owned()),
        });
    }
    Ok(())
}

/// Gets how a page can be read without an account.
///
/// By its own public link, and by those of pages above it.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/public-link",
    tag = "sharing",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("none")),
        ("x-level" = json!("full")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    responses(
        (status = 200, description = "The link, if there is one", body = PagePublicLink),
        Refusals,
    )
)]
pub(crate) async fn get_public_link(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
) -> Result<Json<PagePublicLink>, AppError> {
    let db = state.db();
    let page = db.page_access(&scope, page_id, AccessLevel::Full).await?;
    let found = db.page_public_link(&page).await?;
    Ok(Json(PagePublicLink {
        allowed: allowed(&state, found.allowed),
        ..found
    }))
}

/// Makes a public link: an address by which anybody can read a page.
///
/// With `page_and_below` also the pages below it, but for restricted ones and what is below those. Visitors
/// can change nothing. The link works for as long as the caller has full access to the page.
/// `forbidden`: public links are turned off. `conflict`: the page has one. `page_trashed`: the page is in the
/// trash.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/public-link",
    tag = "sharing",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("share")),
        ("x-level" = json!("full")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    request_body = PublicLinkSettings,
    responses(
        (status = 201, description = "The link, and its address, shown only now", body = CreatedPublicLink),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn create_public_link(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    Body(settings): Body<PublicLinkSettings>,
) -> Result<(StatusCode, Json<CreatedPublicLink>), AppError> {
    require_future(settings)?;
    let db = state.db();
    db.page_access(&scope, page_id, AccessLevel::Full).await?;
    require_on(&state)?;
    let (secret, hash) = new_secret()?;
    let link = db.create_public_link(&scope, page_id, settings, &hash);
    let made = with_address(&state, link.await?, &secret);
    Ok((StatusCode::CREATED, Json(made)))
}

/// Changes what a public link shows, and when it ends.
///
/// The address stays. The caller keeps the link from now on: it works for as long as they have full access to
/// the page. `not_found` also for a page without a link.
#[utoipa::path(
    put,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/public-link",
    tag = "sharing",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("share")),
        ("x-level" = json!("full")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    request_body = PublicLinkSettings,
    responses(
        (status = 200, description = "The link", body = PublicLink),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn change_public_link(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    Body(settings): Body<PublicLinkSettings>,
) -> Result<Json<PublicLink>, AppError> {
    require_future(settings)?;
    let link = state.db().change_public_link(&scope, page_id, settings);
    Ok(Json(link.await?))
}

/// Ends the public link of a page, at once.
///
/// It is done as well if there is none. Links of pages above may still show the page.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/public-link",
    tag = "sharing",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("share")),
        ("x-level" = json!("full")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    responses(
        (status = 204, description = "The page has no link"),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn revoke_public_link(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
) -> Result<StatusCode, AppError> {
    state.db().revoke_public_link(&scope, page_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Gives a public link a new address, because the old one cannot be shown again.
///
/// The old address stops working. Everything else stays, and the caller keeps the link from now on.
/// `not_found` also for a page without a link.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/public-link/address",
    tag = "sharing",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("share")),
        ("x-level" = json!("full")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    responses(
        (status = 200, description = "The link, and its address, shown only now", body = CreatedPublicLink),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn renew_public_link(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
) -> Result<Json<CreatedPublicLink>, AppError> {
    let (secret, hash) = new_secret()?;
    let link = state.db().renew_public_link(&scope, page_id, &hash).await?;
    Ok(Json(with_address(&state, link, &secret)))
}
