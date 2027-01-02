//! The public links of a page, for whoever has full access to it. A person at a browser: a program that shares a
//! page with everybody would be too much to agree to by one line, and none is handed the address of a link.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use time::OffsetDateTime;
use zettel_api::{
    AccessLevel, ChangePublicLink, ChangedPublicLink, CreatedPublicLink, PageId, PagePublicLinks,
    PublicLink, PublicLinkEdit, PublicLinkId, PublicLinkSecret, PublicLinkSettings, ShownAddress,
    Timestamp, WorkspaceId,
};
use zettel_db::Scope;
use zettel_db::public::{AskedAddress, LinkPlace, LinksOfPage, NewAddress};

use super::address::{address_of, closed_words};
use crate::app_error::AppError;
use crate::auth::{FullMemberSession, Scoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::pages::PagePath;
use crate::{ApiError, AppState};

/// `{page_id}` and `{link_id}` in the path, with the workspace left to `Scoped`.
#[derive(Debug, Deserialize)]
pub(crate) struct LinkPath {
    page_id: PageId,
    link_id: PublicLinkId,
}

/// A new address for a link of the workspace that `scope` is in.
fn new_address(
    state: &AppState,
    scope: &Scope,
    link: PublicLinkId,
) -> Result<(PublicLinkSecret, NewAddress), AppError> {
    let workspace = scope.workspace_id();
    state.addresses().make(LinkPlace { workspace, link })
}

fn with_address(
    state: &AppState,
    link: PublicLink,
    secret: &PublicLinkSecret,
) -> CreatedPublicLink {
    CreatedPublicLink {
        link,
        address: address_of(&state.config().public_url, secret),
    }
}

/// A link that has ended before it begins would only look like one.
fn require_future(ends_at: Option<Timestamp>) -> Result<(), AppError> {
    let ends_at = ends_at.map(OffsetDateTime::from);
    if ends_at.is_some_and(|at| at <= OffsetDateTime::now_utc()) {
        return Err(AppError::bad_request("ends_at", "this moment has passed"));
    }
    Ok(())
}

/// Lists the public links of a page, newest first.
///
/// With them the pages above whose links show this page as well. There are 20 links at most, so this is all of
/// them. None of them comes with its address.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/public-links",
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
        (status = 200, description = "The links of the page", body = PagePublicLinks),
        Refusals,
    )
)]
pub(crate) async fn list_page_public_links(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
) -> Result<Json<PagePublicLinks>, AppError> {
    let db = state.db();
    let page = db.page_access(&scope, page_id, AccessLevel::Full).await?;
    Ok(Json(db.page_public_links(&page).await?))
}

/// Makes a public link: an address by which anybody can read a page.
///
/// With `page_and_below` also the pages below it, but for restricted ones and what is below those, and with
/// `page_below_and_values` the columns and the values of the databases among them too. Visitors can change nothing. The link works for as long as the caller has full access to the page. A page has 20
/// links at most. `forbidden`: public links are turned off. `conflict`: the page has 20. `page_trashed`: the
/// page is in the trash.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/public-links",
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
        (status = 201, description = "The link, and its address", body = CreatedPublicLink),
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
    require_future(settings.ends_at)?;
    let db = state.db();
    db.page_access(&scope, page_id, AccessLevel::Full).await?;
    let (secret, address) = new_address(&state, &scope, PublicLinkId::generate())?;
    let link = db.create_public_link(&scope, page_id, &settings, &address);
    let made = with_address(&state, link.await?, &secret);
    Ok((StatusCode::CREATED, Json(made)))
}

/// Ends every public link of a page, at once.
///
/// It is done as well if there is none. Links of pages above may still show the page.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/public-links",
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
pub(crate) async fn revoke_page_public_links(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
) -> Result<StatusCode, AppError> {
    let all = LinksOfPage::All;
    state.db().revoke_public_links(&scope, page_id, all).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Changes the name of a public link, what it shows, or when it ends.
///
/// What is left out stays, and so does the address. The caller keeps the link from now on: it works for as long as
/// they have full access to the page. `value_changed`: it has another value by now than the `expected_…` beside it, and
/// nothing is changed. To undo a change, send the `was` of the answer. `not_found` also for a link that the page does
/// not have.
#[utoipa::path(
    patch,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/public-links/{link_id}",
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
        ("link_id" = PublicLinkId, Path),
    ),
    request_body = ChangePublicLink,
    responses(
        (status = 200, description = "The link, and what was there before", body = ChangedPublicLink),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn change_public_link(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    PathParams(LinkPath { page_id, link_id }): PathParams<LinkPath>,
    Body(change): Body<ChangePublicLink>,
) -> Result<Json<ChangedPublicLink>, AppError> {
    let edit = PublicLinkEdit::try_from(change)?;
    require_future(edit.new_end())?;
    let link = (page_id, link_id);
    let link = state.db().change_public_link(&scope, link, &edit);
    Ok(Json(link.await?))
}

/// Takes a public link over, so that the caller keeps it from now on.
///
/// It works for as long as they have full access to the page, and no longer by the right of whoever kept it
/// before. Nothing else about the link changes, and the request says nothing else: what the link shows and when
/// it ends are what the server has, not what the caller last saw. `not_found` also for a link that the page does
/// not have.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/public-links/{link_id}/keeper",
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
        ("link_id" = PublicLinkId, Path),
    ),
    responses(
        (status = 200, description = "The link", body = PublicLink),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn take_public_link(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    PathParams(LinkPath { page_id, link_id }): PathParams<LinkPath>,
) -> Result<Json<PublicLink>, AppError> {
    let link = state.db().keep_public_link(&scope, (page_id, link_id));
    Ok(Json(link.await?))
}

/// Ends one public link of a page, at once.
///
/// It is done as well if the page has no such link. The other links of the page go on, and so do links of
/// pages above that show it.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/public-links/{link_id}",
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
        ("link_id" = PublicLinkId, Path),
    ),
    responses(
        (status = 204, description = "The page has no such link"),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn revoke_public_link(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    PathParams(LinkPath { page_id, link_id }): PathParams<LinkPath>,
) -> Result<StatusCode, AppError> {
    let one = LinksOfPage::One(link_id);
    state.db().revoke_public_links(&scope, page_id, one).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Reads the address of a public link again.
///
/// For a person with full access to the page, at a browser, and for nobody else. Each time that
/// it is shown is written to the log of the workspace. It is a POST, though it changes nothing else: an answer
/// with a secret in it, and a line in the log that says who asked, are only for a page of this server, and no
/// link on another site leads here.
/// `shown_once`: the address cannot be shown again. Nothing is kept of it, because the link is older than that, or
/// it was sealed with another secret key than the server has now. A new address can be had. `not_found` also for a link that the page does not have.
/// `page_trashed`: the page is in the trash, where it has no link.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/public-links/{link_id}/address/read",
    tag = "sharing",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("read")),
        ("x-level" = json!("full")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("link_id" = PublicLinkId, Path),
    ),
    responses(
        (status = 200, description = "The address, or that it cannot be shown again", body = ShownAddress),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn read_public_link_address(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    PathParams(LinkPath { page_id, link_id }): PathParams<LinkPath>,
) -> Result<Json<ShownAddress>, AppError> {
    let open = |stored: &_| state.addresses().open(stored);
    let asked = state
        .db()
        .show_public_link_address(&scope, page_id, link_id, &open);
    Ok(Json(match asked.await? {
        AskedAddress::Given(secret) => ShownAddress::Address {
            address: address_of(&state.config().public_url, &secret),
        },
        AskedAddress::Closed(why) => {
            if let Some(why) = closed_words(why) {
                let (workspace, link) = (scope.workspace_id().0, link_id.0);
                tracing::warn!(%workspace, %link, "the address of a public link does not open: {why}");
            }
            ShownAddress::ShownOnce
        }
    }))
}

/// Gives a public link a new address.
///
/// The old address stops working at once. Everything else stays, and the caller keeps the link from now on.
/// `not_found` also for a link that the page does not have.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/public-links/{link_id}/address",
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
        ("link_id" = PublicLinkId, Path),
    ),
    responses(
        (status = 200, description = "The link, and its new address", body = CreatedPublicLink),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn renew_public_link(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    PathParams(LinkPath { page_id, link_id }): PathParams<LinkPath>,
) -> Result<Json<CreatedPublicLink>, AppError> {
    let (secret, address) = new_address(&state, &scope, link_id)?;
    let link = state.db().renew_public_link(&scope, page_id, &address);
    Ok(Json(with_address(&state, link.await?, &secret)))
}
