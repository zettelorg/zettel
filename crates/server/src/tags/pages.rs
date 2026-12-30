//! Which pages have which tags.

use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use zettel_api::{
    AccessLevel, PageId, PageList, PagesTagging, Tag, TagId, TagPages, TaggedPages, TagsOfPage,
    WorkspaceId,
};

use super::TagPath;
use crate::activity::name_pages;
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::{After, Body, PathParams, Query};
use crate::pages::PagePath;
use crate::{ApiError, AppState};

/// `{page_id}` and `{tag_id}` in the path, with the workspace left to `PageScoped`.
#[derive(Debug, Deserialize)]
pub(crate) struct TagOnPage {
    page_id: PageId,
    tag_id: TagId,
}

/// Lists the pages that have a tag, by id and 100 at a time.
///
/// Only those that the caller can see, and none that is in the trash. A tag that `list_tags` does not show the
/// caller is `not_found`.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/tags/{tag_id}/pages",
    tag = "tags",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("tag_id" = TagId, Path),
        ("after" = Option<PageId>, Query, description = "The `next` of the part before this one; left out for the first part"),
    ),
    responses(
        (status = 200, description = "One part of the pages", body = PageList),
        Refusals,
    )
)]
pub(crate) async fn list_tagged_pages(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(TagPath { tag_id }): PathParams<TagPath>,
    Query(After { after }): Query<After>,
) -> Result<Json<PageList>, AppError> {
    Ok(Json(state.db().tagged_pages(&scope, tag_id, after).await?))
}

/// Lists the tags on a page, by name.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/tags",
    tag = "tags",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    responses(
        (status = 200, description = "The tags of the page", body = [Tag]),
        Refusals,
    )
)]
pub(crate) async fn list_tags_on_page(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
) -> Result<Json<Vec<Tag>>, AppError> {
    let access = state.db().page_access(&scope, page_id, AccessLevel::View);
    Ok(Json(state.db().tags_on_page(&access.await?).await?))
}

/// Puts a tag on a page.
///
/// A page that has it already stays as it is. `page_trashed`: the page is in the trash. `conflict`: it has
/// 100 tags, which is the most.
#[utoipa::path(
    put,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/tags/{tag_id}",
    tag = "tags",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("change")),
        ("x-level" = json!("edit")),
        ("x-in-space" = json!(true)),
        // `tag_pages` does it too, and takes the name of the tag.
        ("x-mcp" = json!("off")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("tag_id" = TagId, Path),
    ),
    responses(
        (status = 200, description = "The tags of the page now", body = TagsOfPage),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn tag_page(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(TagOnPage { page_id, tag_id }): PathParams<TagOnPage>,
) -> Result<Json<TagsOfPage>, AppError> {
    let tagged = state.db().tag_page(&scope, page_id, tag_id);
    Ok(Json(tagged.await?))
}

/// Takes a tag off a page.
///
/// A page that does not have it stays as it is, also if there is no such tag at all. `page_trashed`: the page is in the trash.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/tags/{tag_id}",
    tag = "tags",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("change")),
        ("x-level" = json!("edit")),
        ("x-in-space" = json!(true)),
        // `tag_pages` does it too, and takes the name of the tag.
        ("x-mcp" = json!("off")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("tag_id" = TagId, Path),
    ),
    responses(
        (status = 200, description = "The tags of the page now", body = TagsOfPage),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn untag_page(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(TagOnPage { page_id, tag_id }): PathParams<TagOnPage>,
) -> Result<Json<TagsOfPage>, AppError> {
    let tagged = state.db().untag_page(&scope, page_id, tag_id);
    Ok(Json(tagged.await?))
}

/// Puts tags on pages and takes others off them, by name: on 1 to 100 pages, or on none if one cannot be changed.
///
/// `add` are the names of tags that all of the pages have afterwards, `remove` those that none of them has. A name that
/// differs from that of a tag only in case or accents is that tag. Any other name in `add` makes a new tag, but not for a
/// guest and not for a token for one space: they can use the tags that they see, and are told which name is unknown
/// (`not_found`). A name in `remove` that is no tag changes nothing, and one that differs from
/// several tags only in accents takes all of them off. A page that is named twice counts once, and what is
/// below a page is not changed with it. It takes `edit` on each page. The answer has the tags of every page now, and `was`
/// where they were others.
///
/// An error about a tag names that. One about some of the pages has the code of the first one, and names all of these
/// in `message`, each with its reason: `not_found` for pages that are not there or that you cannot see, `page_trashed`
/// for those in the trash, `conflict` for those that would have more than 100 tags. `bad_request`: a tag is in both
/// lists. `conflict` also if the workspace would have more than 5,000.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/tags",
    tag = "tags",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("change")),
        ("x-level" = json!("edit")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    request_body = TagPages,
    responses(
        (status = 200, description = "The pages with their tags", body = TaggedPages),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn tag_pages(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    Body(change): Body<TagPages>,
) -> Result<Json<TaggedPages>, AppError> {
    name_pages(&state, &scope, &change.page_ids).await?;
    let change = PagesTagging::try_from(change)?;
    Ok(Json(state.db().tag_pages(&scope, &change).await?))
}
