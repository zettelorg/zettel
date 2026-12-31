//! Some levels of the tree in one answer, for programs.

use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use zettel_api::{PageId, PageTree, PartOf, SpaceId, TreeDepth, TreePlace, WorkspaceId};
use zettel_db::{PageIds, TreeFrom, WantedTree};

use super::read::comma_separated_if_any;
use crate::AppState;
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::Query;

/// What can be asked for in the address, beside the part of the list.
#[derive(Debug, Deserialize)]
pub(crate) struct Asked {
    #[serde(default, deserialize_with = "comma_separated_if_any")]
    page_ids: Option<PageIds>,
    space_id: Option<SpaceId>,
    depth: Option<TreeDepth>,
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

impl Asked {
    /// What it means together with the part of the list that is asked for.
    fn wanted(self, part: PartOf<PageTree>) -> Result<WantedTree, AppError> {
        let start = match (self.page_ids, self.space_id) {
            (None, None) => TreeFrom::Everything,
            (None, Some(space)) => TreeFrom::Space(space),
            (Some(pages), None) => TreeFrom::Pages(pages),
            (Some(_), Some(_)) => {
                let message = "leave out `space_id`: `page_ids` already says where";
                return Err(AppError::bad_request("space_id", message));
            }
        };
        let from = match part.after {
            None => start,
            Some(after) if is_of(after.place(), &start) => TreeFrom::After(after),
            Some(_) => {
                let message =
                    "`after` goes on with another list: send it without `page_ids` and `space_id`";
                return Err(AppError::bad_request("after", message));
            }
        };
        Ok(WantedTree {
            depth: self.depth.unwrap_or_else(|| from.usual_depth()),
            from,
            limit: part.limit,
        })
    }
}

/// Shows the tree of pages: of all spaces, of one, or below some pages.
///
/// It has a few levels, in the order that people see. Without `page_ids` and `space_id` it has every space that the
/// caller can open, with the pages at its top, and further down only for a `depth`. For everything in few requests, send
/// `depth` 5 and `limit` 500 each time. `subpages` says how many pages are directly below an item, and they are in the
/// answer all together or not at all. So to read on, ask for every item that has `subpages` and none of them behind it:
/// up to 100 pages in one request, as `page_ids`, and a space as `space_id`. Every page of `page_ids` is in the answer,
/// in that order, with what is below it as far as there is room, the shortest lists first. One that is missing is in the
/// trash, or the caller cannot open it. `limit` does not count what you name yourself. Only a list that is too long for
/// any answer is cut: `next` says where it goes on, and is sent as `after`, without `page_ids` and `space_id` if you
/// like: it says by itself which list that is. The rows of a database are counted as its `subpages`, and shown only if
/// the database itself is in `page_ids`. Pages in something that the caller cannot open come last, as `detached`, but not
/// with `page_ids`. What is in the trash is left out. `bad_request`: `after` is in a list that is not here any more, so
/// ask from the beginning.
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
        ("page_ids" = Option<Vec<PageId>>, Query, style = Form, explode = false, description = "1 to 100 pages, to show what is below them"),
        ("space_id" = Option<SpaceId>, Query, description = "Only what is in this space"),
        ("depth" = Option<TreeDepth>, Query, description = "1 to 5 levels below the first; 2 by default, 1 for all spaces"),
        PartOf<PageTree>,
    ),
    responses(
        (status = 200, description = "Some levels of the tree", body = PageTree),
        Refusals,
    )
)]
pub(crate) async fn get_page_tree(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    Query(part): Query<PartOf<PageTree>>,
    Query(asked): Query<Asked>,
) -> Result<Json<PageTree>, AppError> {
    let wanted = asked.wanted(part)?;
    Ok(Json(state.db().page_tree(&scope, &wanted).await?))
}

#[cfg(test)]
mod tests {
    use axum::extract::Query as Read;
    use axum::http::Uri;
    use zettel_api::{Limit, Position, TreeCursor};

    use super::*;

    fn wanted(query: &str) -> Result<WantedTree, String> {
        let uri: Uri = format!("/tree?{query}").parse().unwrap();
        let Read(asked) = Read::<Asked>::try_from_uri(&uri).map_err(|it| it.body_text())?;
        let part = Read::<PartOf<PageTree>>::try_from_uri(&uri).map_err(|it| it.body_text());
        asked
            .wanted(part?.0)
            .map_err(|error: AppError| error.to_string())
    }

    fn usual(from: TreeFrom) -> WantedTree {
        WantedTree {
            depth: from.usual_depth(),
            from,
            limit: Limit::USUAL,
        }
    }

    #[test]
    fn a_tree_is_about_some_pages_or_one_space_or_everything() {
        let (page, other, space) = (PageId::generate(), PageId::generate(), SpaceId::generate());
        assert_eq!(wanted(""), Ok(usual(TreeFrom::Everything)));
        let of_pages = WantedTree {
            from: TreeFrom::Pages(vec![page, other].try_into().unwrap()),
            depth: TreeDepth::MAX,
            limit: Limit::ONE,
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

    /// The first look at a workspace has to be a small one, and so has the rest of it.
    #[test]
    fn everything_is_shown_less_deep_than_one_place() {
        let depth = |query: &str| wanted(query).unwrap().depth.get();
        let id = PageId::generate().0;
        assert_eq!(depth(""), 1);
        assert_eq!(depth(&format!("space_id={id}")), 2);
        assert_eq!(depth(&format!("page_ids={id}")), 2);
        assert_eq!(depth("depth=3"), 3);
        let after = |space_id| {
            let id = PageId::generate();
            let cursor = TreeCursor::from(TreePlace::Detached { space_id, id });
            depth(&format!("after={}", String::from(cursor)))
        };
        assert_eq!(after(None), 1);
        assert_eq!(after(Some(SpaceId::generate())), 2);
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
