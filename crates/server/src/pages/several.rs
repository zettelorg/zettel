//! One change to several pages: all of them, or none.

use axum::Json;
use axum::extract::State;
use zettel_api::{
    MovePages, MovedPages, PagesMove, PagesRestore, PublicConsent, SeveralPages, TrashPages,
    TrashedPages, WorkspaceId,
};

use crate::activity::name_pages;
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::{Body, Publishing, Query};
use crate::{ApiError, AppState};

/// Moves pages, and everything below them, to another place: 1 to 100 of them, or none if one cannot go.
///
/// `parent_page_id` or `space_id` says what they go in, or `before_page_id` or `after_page_id` which page they go beside.
/// If one of the first two is sent with one of the last two, the page beside which they go has to be there still, or
/// nothing is moved (`bad_request`). They stand there in the order of `page_ids`. A page that is named twice counts once, where it is
/// named first. One that is below another one of them goes along with that and stays in it (`went_along`): to have it
/// beside the other one, move it by itself. It takes `edit` on each page and on where they go. A move that changes who can
/// see a page takes `full` on it as well, for a token the scope `full`, and the answer says then who has come and who has
/// gone (`readers`: the first 25 of them, and how many others). With `access_change` as `ask` it moves nothing then, and answers `access_would_change`. `was` says
/// where the pages were: to undo the move, call this again with each of its entries, as it is.
///
/// An error about some of the pages has the field `page_ids` and the code of the first one, and names all of these in
/// `message`, each with its reason: `not_found` for those that are not there or that you cannot see, `page_trashed` for
/// those in the trash, `conflict` if they would go into one of them or below it, `would_be_public` if a public link
/// would show them, which only a person can agree to. One about the place has the field that says it, such as
/// `parent_page_id`. `too_many_pages`: more pages would go to another space, or get other readers, than one move takes
/// along.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/move",
    tag = "pages",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("change")),
        ("x-level" = json!("edit")),
        ("x-in-space" = json!(true)),
        ("x-mcp" = json!("core")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("public" = Option<PublicConsent>, Query, description = "`accept` if anybody may read them afterwards, because a public link of a page above shows them. Without that it is refused then. It is ignored from a program"),
    ),
    request_body = MovePages,
    responses(
        (status = 200, description = "The pages in their new place", body = MovedPages),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn move_pages(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    Query(Publishing { public }): Query<Publishing>,
    Body(to): Body<MovePages>,
) -> Result<Json<MovedPages>, AppError> {
    name_pages(&state, &scope, &to.page_ids).await?;
    let scope = scope.publishing(public);
    let to = PagesMove::try_from(to)?;
    Ok(Json(state.db().move_pages(&scope, &to).await?))
}

/// Puts pages and everything below them in the trash: 1 to 100 of them, or none if one cannot go.
///
/// Nothing is deleted: `restore_pages` with the same `page_ids` brings all of it back. A page that is named twice counts
/// once. One that is below another one of them goes along with that, and comes back with it (`went_along`). It takes `edit`
/// on each page.
/// An error about some of the pages has the code of the first one, and names all of these in `message`, each with its
/// reason: `not_found` for those that are not there or that you cannot see, `page_trashed` for those that are in the
/// trash already.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/trash",
    tag = "pages",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("change")),
        ("x-level" = json!("edit")),
        ("x-in-space" = json!(true)),
        ("x-mcp" = json!("core")),
    ),
    params(("workspace_id" = WorkspaceId, Path)),
    request_body = TrashPages,
    responses(
        (status = 200, description = "The pages, which are in the trash now", body = TrashedPages),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn trash_pages(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    Body(pages): Body<TrashPages>,
) -> Result<Json<TrashedPages>, AppError> {
    name_pages(&state, &scope, &pages.page_ids).await?;
    let pages = SeveralPages::try_from(pages)?;
    Ok(Json(state.db().trash_pages(&scope, &pages).await?))
}

/// Takes pages out of the trash, each with what went there together with it: 1 to 100 of them, or none if one cannot come.
///
/// Each goes back to where it was if nothing else is said. With `parent_page_id`, `space_id`, `before_page_id` or
/// `after_page_id` they go to that place, in the order of `page_ids` and by the rules of `move_pages`,
/// `access_would_change` included. A page that is named twice counts once. One that is below another one of them stays in
/// that: it comes back with it (`went_along`), or goes back into it if it was put in the trash by itself. It takes `edit`
/// on each page. If other people can see them there, the answer says who has come and who has gone
/// (`readers`: the first 25 of them, and how many others). `was` says where they were, if they went to another place: to undo that,
/// send each entry to `move_pages`, as it is.
///
/// An error about some of the pages has the field `page_ids` and the code of the first one, and names all of these in
/// `message`, each with its reason: `not_found` for those that are not there or that you cannot see, `conflict` for
/// those that are not in the trash, `parent_trashed` for those that were in a page which stays in the trash: name that
/// one too, or say another place. `would_be_public`: a public link would show them, and only a person can agree to
/// that. One about the place has the field that says it. `too_many_pages`: more pages would go to another space, or get
/// other readers, than one move takes along.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/restore",
    tag = "pages",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("change")),
        ("x-level" = json!("edit")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("public" = Option<PublicConsent>, Query, description = "`accept` if anybody may read them afterwards, because a public link of a page above shows them. Without that it is refused then. It is ignored from a program"),
    ),
    request_body = MovePages,
    responses(
        (status = 200, description = "The restored pages", body = MovedPages),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn restore_pages(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    Query(Publishing { public }): Query<Publishing>,
    Body(to): Body<MovePages>,
) -> Result<Json<MovedPages>, AppError> {
    name_pages(&state, &scope, &to.page_ids).await?;
    let scope = scope.publishing(public);
    let to = PagesRestore::try_from(to)?;
    Ok(Json(state.db().restore_pages(&scope, &to).await?))
}
