//! Making, changing, moving and copying pages.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{
    AndFiles, ChangePage, ChangedPage, CreatedPage, DuplicatePage, DuplicatedPage, MovePage,
    MovedPage, NewPage, PageEdit, PageId, PageMove, PublicConsent, WorkspaceId,
};

use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::{AnswerBy, Body, PathParams, Publishing, Query};
use crate::pages::PagePath;
use crate::{ApiError, AppState, content};

/// Makes a page in a space or below another page.
///
/// `parent_page_id` or `space_id` says what it goes in, or `before_page_id` or `after_page_id` which page it goes beside.
/// That takes `edit` on the page or the space it goes in. If two of them are sent, a page beside which it goes has to be
/// in the other one. `tags` are names: `list_tags` says which there are. A name that differs from one of those only in case
/// or accents is that one, and any other makes a new tag, but not for a guest and not for a token for one space: they are
/// told which name is unknown (`not_found`). The page, its text, its tags and its `files` are stored together, or nothing is, and
/// `lost` names what of the text a page cannot hold. If one of the `files` does not come, there is no page, and the error says
/// what to do. `still_fetching`: one has not come yet. Leave the title out of the `markdown`: the page shows it above its
/// text, and a first heading that says the same is left out. `page_trashed`: the parent is in the trash, or the page to
/// go before or after. `bad_request`: that page is none that the caller can see, or it is somewhere else. `payload_too_large`: the request has over
/// 1 MiB, or the text is too much for one page.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages",
    tag = "pages",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("add")),
        ("x-level" = json!("edit")),
        ("x-in-space" = json!(true)),
        ("x-mcp" = json!("core")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    request_body = NewPage,
    responses(
        (status = 201, description = "The new page", body = CreatedPage),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn create_page(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    by: AnswerBy,
    Body(new): Body<NewPage>,
) -> Result<(StatusCode, Json<CreatedPage>), AppError> {
    let page = content::create(&state, &scope, AndFiles::try_from(new)?, by).await?;
    Ok((StatusCode::CREATED, Json(page)))
}

/// Changes the title, the icon or the other names of a page, or several of them.
///
/// What is left out stays. An `icon` of `""` and `other_names` of `[]` take away what is there. All of it is changed, or
/// nothing is. `was` in the answer has what is another one now, as it was before: send it back to undo the change. It says
/// with `expected_titles`, `expected_icon` and `expected_other_names` what it may replace, so it replaces nothing that
/// somebody has written since. `title_changed`: the page has a title that is not among the `expected_titles`.
/// `value_changed`: the same for its icon and its other names.
/// `page_trashed`: the page is in the trash.
#[utoipa::path(
    patch,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}",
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
        ("page_id" = PageId, Path),
    ),
    request_body = ChangePage,
    responses(
        (status = 200, description = "The changed page", body = ChangedPage),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn change_page(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    Body(said): Body<ChangePage>,
) -> Result<Json<ChangedPage>, AppError> {
    let edit = PageEdit::try_from(said)?;
    Ok(Json(state.db().edit_page(&scope, page_id, &edit).await?))
}

/// Moves a page, and everything below it, to another place.
///
/// `parent_page_id` or `space_id` says what it goes in, or `before_page_id` or `after_page_id` which page it goes beside.
/// If one of the first two is sent with one of the last two, the page beside which it goes has to be there still, or
/// nothing is moved (`bad_request`). It takes `edit` on the page and on where it goes. A move that changes who can see the page takes `full` on it as well, for a token the scope
/// `full`, and the answer says then who has come and who has gone (`readers`: the first 25 of them, and how many others). With `access_change` as `ask` it moves
/// nothing then, and answers `access_would_change`. If a public link shows the page there, and did not before, that takes
/// `full` as well and is `would_be_public`: only a person can agree to it. `conflict`: the page would be below itself.
/// `page_trashed`: the page, its new parent or the page to go before or after is in the trash. `too_many_pages`: more pages would go to another space, or
/// get other readers, than one move takes along. `was` in the answer is where the page was: send it back to undo the move.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/move",
    tag = "pages",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("change")),
        ("x-level" = json!("edit")),
        ("x-in-space" = json!(true)),
        // `move_pages` does it too.
        ("x-mcp" = json!("off")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("public" = Option<PublicConsent>, Query, description = "`accept` if anybody may read it afterwards, because a public link of a page above shows it. Without that it is refused then. It is ignored from a program"),
    ),
    request_body = MovePage,
    responses(
        (status = 200, description = "The page in its new place", body = MovedPage),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn move_page(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    Query(Publishing { public }): Query<Publishing>,
    Body(to): Body<MovePage>,
) -> Result<Json<MovedPage>, AppError> {
    let scope = scope.publishing(public);
    let to = PageMove::try_from(to)?;
    Ok(Json(state.db().move_page(&scope, page_id, &to).await?))
}

/// Copies a page with its text and files next to the original, with or without the pages below it.
///
/// `subpages` as `all` copies those too. Left out, they are not copied.
/// It takes `edit` on the page or the space the original is in. Nobody's access is copied: the
/// copy inherits from its parent, and the copy of a restricted page belongs to the caller alone.
/// Links between the pages that are copied lead to the copies. Comments and older versions stay behind.
/// `forbidden` also for a guest who copies a restricted page. `conflict`: more than 1,000 pages or 64 MiB
/// of text. `page_trashed`: the page is in the trash. `page_damaged`: the text of one of the pages has to be
/// recovered first.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/duplicate",
    tag = "pages",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("add")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    request_body = DuplicatePage,
    responses(
        (status = 201, description = "The copy", body = DuplicatedPage),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn duplicate_page(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    Body(DuplicatePage { subpages }): Body<DuplicatePage>,
) -> Result<(StatusCode, Json<DuplicatedPage>), AppError> {
    let copied = content::duplicate(&state, &scope, page_id, subpages).await?;
    Ok((StatusCode::CREATED, Json(copied)))
}
