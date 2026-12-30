//! The tree, and single pages.

use axum::Json;
use axum::extract::State;
use serde::de::{Error as _, IntoDeserializer as _};
use serde::{Deserialize, Deserializer};
use zettel_api::{AccessLevel, Page, PageId, PageNode, TreePage, WorkspaceId};
use zettel_db::PageIds;

use crate::AppState;
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::{After, PathParams, Query};
use crate::pages::PagePath;

/// `?ids=a,b,c`
#[derive(Debug, Deserialize)]
pub(crate) struct Wanted {
    #[serde(deserialize_with = "comma_separated")]
    ids: PageIds,
}

/// The same where the list can be left out.
pub(super) fn comma_separated_if_any<'de, D: Deserializer<'de>>(
    text: D,
) -> Result<Option<PageIds>, D::Error> {
    let text = String::deserialize(text)?;
    if text.is_empty() {
        let why = "this needs 1 to 100 ids: leave it out for everything";
        return Err(D::Error::custom(why));
    }
    read_ids(&text).map(Some)
}

fn comma_separated<'de, D: Deserializer<'de>>(text: D) -> Result<PageIds, D::Error> {
    read_ids(&String::deserialize(text)?)
}

fn read_ids<E: serde::de::Error>(text: &str) -> Result<PageIds, E> {
    let ids = text
        .split(',')
        .map(|id| PageId::deserialize(id.into_deserializer()));
    PageIds::try_from(ids.collect::<Result<Vec<_>, E>>()?).map_err(E::custom)
}

/// Lists the pages the caller can see, by id and 5,000 at a time, without those in the trash and the rows of databases they can open.
///
/// They come as a flat list. Each says what it is below, unless the caller cannot see that page.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/tree",
    tag = "pages",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
        ("x-mcp" = json!("core")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("after" = Option<PageId>, Query, description = "The `next` of the part before this one, which is the last id of the part before; left out for the first part"),
    ),
    responses(
        (status = 200, description = "One part of the tree", body = TreePage),
        Refusals,
    )
)]
pub(crate) async fn list_page_tree(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    Query(After { after }): Query<After>,
) -> Result<Json<TreePage>, AppError> {
    Ok(Json(state.db().tree_page(&scope, after).await?))
}

/// Gets up to 100 pages by their ids, without their content.
///
/// A page that is in the trash, that the caller cannot see or that does not exist is left out.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages",
    tag = "pages",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("ids" = Vec<PageId>, Query, style = Form, explode = false, description = "1 to 100 ids, with commas between them"),
    ),
    responses(
        (status = 200, description = "The pages that were found", body = [PageNode]),
        Refusals,
    )
)]
pub(crate) async fn list_pages(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    Query(Wanted { ids }): Query<Wanted>,
) -> Result<Json<Vec<PageNode>>, AppError> {
    Ok(Json(state.db().pages_by_id(&scope, &ids).await?))
}

/// Gets a page without its content, also when it is in the trash.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}",
    tag = "pages",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
        ("x-mcp" = json!("core")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    responses(
        (status = 200, description = "The page", body = Page),
        Refusals,
    )
)]
pub(crate) async fn get_page(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
) -> Result<Json<Page>, AppError> {
    let access = state
        .db()
        .page_access(&scope, page_id, AccessLevel::View)
        .await?;
    Ok(Json(state.db().page(&access).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted(ids: &str) -> Result<Wanted, serde_json::Error> {
        serde_json::from_value(serde_json::json!({ "ids": ids }))
    }

    #[test]
    fn one_to_a_hundred_ids_can_be_asked_for() {
        let id = PageId::generate().0.to_string();
        for (count, is_fine) in [(1, true), (100, true), (101, false)] {
            let ids = vec![id.as_str(); count].join(",");
            assert_eq!(wanted(&ids).is_ok(), is_fine, "{count}");
        }
        let other = PageId::generate();
        let two = wanted(&format!("{id},{}", other.0)).unwrap();
        assert_eq!(two.ids.as_slice().get(1), Some(&other));
        for bad in ["", ",", "x", &format!("{id},"), &format!("{id}, {id}")] {
            assert!(wanted(bad).is_err(), "{bad:?}");
        }
    }
}
