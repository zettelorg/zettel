//! Some levels of the tree in one answer, for programs.

use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use zettel_api::{PageId, PageTree, SpaceId, TreeDepth, TreeItemId, TreeLimit, WorkspaceId};
use zettel_db::{TreeStart, WantedTree};

use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::Query;
use crate::{ApiError, AppState};

/// What can be asked for in the address.
#[derive(Debug, Deserialize)]
pub(crate) struct Asked {
    page_id: Option<PageId>,
    space_id: Option<SpaceId>,
    depth: Option<TreeDepth>,
    limit: Option<TreeLimit>,
    after: Option<TreeItemId>,
}

impl TryFrom<Asked> for WantedTree {
    type Error = AppError;

    fn try_from(asked: Asked) -> Result<Self, AppError> {
        let start = match (asked.page_id, asked.space_id) {
            (None, None) => TreeStart::Everything,
            (None, Some(space)) => TreeStart::Space(space),
            (Some(page), None) => TreeStart::Page(page),
            (Some(_), Some(_)) => {
                return Err(AppError::BadRequest {
                    message: "leave out `space_id`: `page_id` already says where".to_owned(),
                    field: Some("space_id".to_owned()),
                });
            }
        };
        Ok(Self {
            start,
            depth: asked.depth.unwrap_or_default(),
            limit: asked.limit.unwrap_or_default(),
            after: asked.after,
        })
    }
}

/// Shows what is in the workspace, in a space or below a page: a few levels of the tree, in the order that people see.
///
/// Without `page_id` and `space_id` it has every space that the caller can open, with the pages in it. `subpages` says how
/// many pages are directly below an item. If that is more than are shown, ask again with the `id` of the item. The levels are
/// filled one after the other until there are `limit` items. Pages in something that the caller cannot open come last, as
/// `detached`, but not when `page_id` is given. The rows of a database and what is in the trash are left out.
/// `page_trashed`: the page is in the trash. `bad_request`: `after` is not in this list any more, so ask from the beginning.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/page-tree",
    tag = "pages",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = Option<PageId>, Query, description = "Only this page and what is below it"),
        ("space_id" = Option<SpaceId>, Query, description = "Only this space and what is in it. Not together with `page_id`"),
        ("depth" = Option<TreeDepth>, Query, description = "How many levels to show below the first one; 2 if it is left out"),
        ("limit" = Option<TreeLimit>, Query, description = "The most items in one answer; 200 if it is left out"),
        ("after" = Option<TreeItemId>, Query, description = "The `next` of the part before, with the same `page_id` or `space_id`; left out for the first part"),
    ),
    responses(
        (status = 200, description = "Some levels of the tree", body = PageTree),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn get_page_tree(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    Query(asked): Query<Asked>,
) -> Result<Json<PageTree>, AppError> {
    let wanted = asked.try_into()?;
    Ok(Json(state.db().page_tree(&scope, wanted).await?))
}

#[cfg(test)]
mod tests {
    use axum::extract::Query as Read;
    use axum::http::Uri;

    use super::*;

    fn wanted(query: &str) -> Result<WantedTree, String> {
        let uri: Uri = format!("/tree?{query}").parse().unwrap();
        let read = Read::<Asked>::try_from_uri(&uri).map_err(|refused| refused.body_text());
        read?
            .0
            .try_into()
            .map_err(|error: AppError| error.to_string())
    }

    #[test]
    fn a_tree_is_about_one_thing_or_about_everything() {
        let (page, space) = (PageId::generate(), SpaceId::generate());
        let usual = WantedTree {
            start: TreeStart::Everything,
            depth: TreeDepth::default(),
            limit: TreeLimit::default(),
            after: None,
        };
        assert_eq!(wanted(""), Ok(usual));
        let of_page = WantedTree {
            start: TreeStart::Page(page),
            depth: TreeDepth::MAX,
            limit: TreeLimit::MIN,
            after: Some(page.into()),
        };
        let query = format!("page_id={0}&depth=5&limit=1&after={0}", page.0);
        assert_eq!(wanted(&query), Ok(of_page));
        let of_space = WantedTree {
            start: TreeStart::Space(space),
            ..usual
        };
        assert_eq!(wanted(&format!("space_id={}", space.0)), Ok(of_space));
        let both = format!("page_id={}&space_id={}", page.0, space.0);
        assert!(wanted(&both).unwrap_err().contains("`space_id`"));
    }

    #[test]
    fn a_number_that_is_too_large_is_refused_by_its_name() {
        for (query, name) in [
            ("depth=0", "depth"),
            ("depth=6", "depth"),
            ("limit=0", "limit"),
            ("limit=501", "limit"),
            ("after=1", "after"),
        ] {
            let refused = wanted(query).unwrap_err();
            assert!(refused.contains(name), "{query}: {refused}");
        }
    }
}
