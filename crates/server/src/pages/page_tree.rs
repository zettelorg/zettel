//! Some levels of the tree in one answer, for programs.

use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use zettel_api::{
    PageId, PageTree, SpaceId, TreeCursor, TreeDepth, TreeLimit, TreePlace, WorkspaceId,
};
use zettel_db::{DbError, PageIds, Refusal, TreeFrom, WantedTree};

use super::read::comma_separated_if_any;
use crate::AppState;
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::Query;

/// What can be asked for in the address.
#[derive(Debug, Deserialize)]
pub(crate) struct Asked {
    #[serde(default, deserialize_with = "comma_separated_if_any")]
    page_ids: Option<PageIds>,
    space_id: Option<SpaceId>,
    depth: Option<TreeDepth>,
    limit: Option<TreeLimit>,
    after: Option<TreeCursor>,
}

fn wrong(field: &'static str, message: &str) -> AppError {
    AppError::BadRequest {
        message: message.to_owned(),
        field: Some(field.to_owned()),
    }
}

/// Whether a list that is asked for from `start` can go on at `place`. Some send again what they have sent before, and some
/// only the cursor, which is enough: both get the same.
fn is_of(place: &TreePlace, start: &TreeFrom) -> bool {
    match start {
        TreeFrom::Everything | TreeFrom::After(_) => true,
        TreeFrom::Space(space) => match place {
            TreePlace::Top { space_id, .. } => space_id == space,
            TreePlace::Detached { space_id, .. } => *space_id == Some(*space),
            TreePlace::Space(_) | TreePlace::Below { .. } => false,
        },
        TreeFrom::Pages(pages) => match place {
            TreePlace::Below { page_id, .. } => pages.as_slice().contains(page_id),
            TreePlace::Space(_) | TreePlace::Top { .. } | TreePlace::Detached { .. } => false,
        },
    }
}

impl TryFrom<Asked> for WantedTree {
    type Error = AppError;

    fn try_from(asked: Asked) -> Result<Self, AppError> {
        let start = match (asked.page_ids, asked.space_id) {
            (None, None) => TreeFrom::Everything,
            (None, Some(space)) => TreeFrom::Space(space),
            (Some(pages), None) => TreeFrom::Pages(pages),
            (Some(_), Some(_)) => {
                let message = "leave out `space_id`: `page_ids` already says where";
                return Err(wrong("space_id", message));
            }
        };
        let from = match asked.after {
            None => start,
            Some(after) if is_of(after.place(), &start) => TreeFrom::After(after),
            Some(_) => {
                let message =
                    "`after` goes on with another list: send it without `page_ids` and `space_id`";
                return Err(wrong("after", message));
            }
        };
        Ok(Self {
            from,
            depth: asked.depth.unwrap_or_default(),
            limit: asked.limit.unwrap_or_default(),
        })
    }
}

/// Shows what is in the workspace, in a space or below some pages: a few levels of the tree, in the order that people see.
///
/// Without `page_ids` and `space_id` it has every space that the caller can open, with the pages in it. `subpages` says how
/// many pages are directly below an item, and they are in the answer all together or not at all. So to read on, ask for
/// every item that has `subpages` and none of them behind it: up to 100 pages in one request, as `page_ids`, and a space as
/// `space_id`. Every page of `page_ids` is in the answer, in that order, with what is below it as far as there is room, the
/// shortest lists first. One that is missing is in the trash, or the caller cannot open it.
/// Only a list that is too long for any answer is cut: `next` says where it goes on, and is sent as `after`.
/// The rows of a database are counted as its `subpages`, and shown only if the database itself is in `page_ids`. Pages in
/// something that the caller cannot open come last, as `detached`, but not with `page_ids`. What is in the trash is left out.
/// `bad_request`: `after` is in a list that is not here any more, so ask from the beginning.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/page-tree",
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
        ("page_ids" = Option<Vec<PageId>>, Query, style = Form, explode = false, description = "Only these pages and what is below them: 1 to 100 ids, with commas between them"),
        ("space_id" = Option<SpaceId>, Query, description = "Only this space and what is in it. Not together with `page_ids`"),
        ("depth" = Option<TreeDepth>, Query, description = "How many levels to show below the first one; 3 if it is left out"),
        ("limit" = Option<TreeLimit>, Query, description = "The most items in one answer, beside those that you name; 300 if it is left out"),
        ("after" = Option<TreeCursor>, Query, description = "The `next` of the part before. It says which list goes on, so `page_ids` and `space_id` can be left out with it"),
    ),
    responses(
        (status = 200, description = "Some levels of the tree", body = PageTree),
        Refusals,
    )
)]
pub(crate) async fn get_page_tree(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    Query(asked): Query<Asked>,
) -> Result<Json<PageTree>, AppError> {
    let wanted = asked.try_into()?;
    match state.db().page_tree(&scope, &wanted).await {
        Err(DbError::Refused(refusal @ Refusal::NO_SUCH_LIST)) => {
            Err(wrong("after", refusal.message))
        }
        tree => Ok(Json(tree?)),
    }
}

#[cfg(test)]
mod tests {
    use axum::extract::Query as Read;
    use axum::http::Uri;
    use zettel_api::Position;

    use super::*;

    fn wanted(query: &str) -> Result<WantedTree, String> {
        let uri: Uri = format!("/tree?{query}").parse().unwrap();
        let read = Read::<Asked>::try_from_uri(&uri).map_err(|refused| refused.body_text());
        read?
            .0
            .try_into()
            .map_err(|error: AppError| error.to_string())
    }

    fn usual(from: TreeFrom) -> WantedTree {
        WantedTree {
            from,
            depth: TreeDepth::default(),
            limit: TreeLimit::default(),
        }
    }

    #[test]
    fn a_tree_is_about_some_pages_or_one_space_or_everything() {
        let (page, other, space) = (PageId::generate(), PageId::generate(), SpaceId::generate());
        assert_eq!(wanted(""), Ok(usual(TreeFrom::Everything)));
        let of_pages = WantedTree {
            from: TreeFrom::Pages(vec![page, other].try_into().unwrap()),
            depth: TreeDepth::MAX,
            limit: TreeLimit::MIN,
        };
        let query = format!("page_ids={},{}&depth=5&limit=1", page.0, other.0);
        assert_eq!(wanted(&query), Ok(of_pages));
        let of_space = usual(TreeFrom::Space(space));
        assert_eq!(wanted(&format!("space_id={}", space.0)), Ok(of_space));
        let both = format!("page_ids={}&space_id={}", page.0, space.0);
        assert!(wanted(&both).unwrap_err().contains("`space_id`"));
        let ids = vec![page.0.to_string(); 101].join(",");
        assert!(wanted(&format!("page_ids={ids}")).is_err());
        assert!(wanted("page_ids=").is_err());
    }

    /// Whoever sends the same again with `after` gets what somebody gets who sends `after` alone.
    #[test]
    fn a_cursor_says_by_itself_which_list_goes_on() {
        let (page, space) = (PageId::generate(), SpaceId::generate());
        let position = Position::try_from("a0".to_owned()).unwrap();
        let below: TreeCursor = TreePlace::Below {
            page_id: page,
            position,
        }
        .into();
        let apart: TreeCursor = TreePlace::Detached {
            space_id: Some(space),
            id: page,
        }
        .into();
        let (of_page, of_space) = (
            format!("page_ids={}", page.0),
            format!("space_id={}", space.0),
        );
        for (start, cursor, is_fine) in [
            ("", &below, true),
            (&of_page, &below, true),
            (&of_space, &below, false),
            ("", &apart, true),
            (&of_page, &apart, false),
            (&of_space, &apart, true),
        ] {
            let after = String::from(cursor.clone());
            let read = wanted(&format!("{start}&after={after}"));
            let expected = usual(TreeFrom::After(cursor.clone()));
            assert_eq!(read.as_ref().ok(), is_fine.then_some(&expected), "{read:?}");
        }
    }

    #[test]
    fn a_value_that_is_wrong_is_refused_by_its_name() {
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
