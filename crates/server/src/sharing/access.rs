//! Who can open a page.

use axum::Json;
use axum::extract::State;
use zettel_api::{
    AccessChanged, AccessLevel, GrantWish, LevelSet, PageId, PageSharing, PublicConsent,
    RestrictPage, SetAccess, WorkspaceId,
};

use crate::app_error::AppError;
use crate::auth::{FullMember, FullMemberWithFull, Scoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams, Publishing, Query};
use crate::pages::PagePath;
use crate::{ApiError, AppState};

/// Tells who has access to a page, and why.
///
/// That is who may see it or change it. A page or a space above it that the caller cannot open is not named.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/access",
    tag = "sharing",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    responses(
        (status = 200, description = "Who has access", body = PageSharing),
        Refusals,
    )
)]
pub(crate) async fn get_page_access(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
) -> Result<Json<PageSharing>, AppError> {
    let db = state.db();
    let access = db.page_access(&scope, page_id, AccessLevel::View).await?;
    Ok(Json(db.page_sharing(&access).await?))
}

/// Shares a page with someone, changes their level, or stops sharing it with them.
///
/// `{"page_id": "…", "person": "Bob Miller", "level": "edit"}`: say who in one way. It counts for the pages below too.
/// `readers` in the answer says who can do more or less than before: tell the person.
///
/// A page below with a restricted list of its own is not shared with it. Access through a group or `everyone` stays with
/// `none`. The answer says what they can do now with all that they have (`level`), and `readers` has the first 25 people and
/// how many others, or it says only that it is done, if the caller cannot open the page any more.
/// `inherited_access_is_wider`: they would keep
/// more than this through the page or the space above; restrict the page instead. `last_full_access`: nobody would have
/// full access. `conflict`: a guest cannot have full access. `page_trashed`: the page is in the trash.
/// `not_found` also for a person or a group that is not in the workspace. `bad_request`: several people have the name,
/// and are listed.
#[utoipa::path(
    put,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/access",
    tag = "sharing",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("full")),
        ("x-effect" = json!("share")),
        ("x-level" = json!("full")),
        ("x-mcp" = json!("core")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    request_body = SetAccess,
    responses(
        (status = 200, description = "What they can do now", body = LevelSet),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn set_page_access(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberWithFull>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    Body(body): Body<SetAccess>,
) -> Result<Json<LevelSet>, AppError> {
    let wish = GrantWish::try_from(body)?;
    let set = state.db().set_page_grant(&scope, page_id, wish).await?;
    Ok(Json(set))
}

/// Gives a page an access list that stands alone, so that access to what is above it no longer
/// counts.
///
/// `keep` says who can open it then: `current_people`, everybody who can now, or `only_me`. The answer says who can do
/// less than before (`readers`: the first 25 of them, and how many others). `page_trashed`: the page is in the trash.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/access/restrict",
    tag = "sharing",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("full")),
        ("x-effect" = json!("share")),
        ("x-level" = json!("full")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    request_body = RestrictPage,
    responses(
        (status = 200, description = "The access is changed", body = AccessChanged),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn restrict_page(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberWithFull>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    Body(RestrictPage { keep }): Body<RestrictPage>,
) -> Result<Json<AccessChanged>, AppError> {
    Ok(Json(state.db().restrict_page(&scope, page_id, keep).await?))
}

/// Removes a page's own access list, so that whoever can open what is above it can open the page.
///
/// The answer says who can do more or less than before (`readers`: the first 25 of them, and how many others), or only
/// that it is done, if the caller cannot open the page any more. `page_trashed`: the page is in the trash.
/// `would_be_public`: a public link would show the page then.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/access/inherit",
    tag = "sharing",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("full")),
        ("x-effect" = json!("share")),
        ("x-level" = json!("full")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("public" = Option<PublicConsent>, Query, description = "`accept` if anybody may read it afterwards, because a public link of a page above shows it. Without that it is refused then. It is ignored from a program"),
    ),
    responses(
        (status = 200, description = "The access is changed", body = AccessChanged),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn inherit_page_access(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberWithFull>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    Query(Publishing { public }): Query<Publishing>,
) -> Result<Json<AccessChanged>, AppError> {
    let scope = scope.publishing(public);
    let changed = state.db().inherit_page_access(&scope, page_id).await?;
    Ok(Json(changed))
}
