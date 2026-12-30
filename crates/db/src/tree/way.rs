//! The way to a page: the space and the pages that it is in, as its reader may know them, and its address.

use sqlx::FromRow;
use zettel_api::{PageId, PathStep, WorkspaceSlug};

use crate::codec::decode;
use crate::{DbError, Scope};

/// Where a page is, as one reader is told it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Way {
    /// From the space down, without the page itself.
    pub path: Vec<PathStep>,
    /// Where a browser opens the page.
    pub url: String,
}

/// The way to `p`, a page, in a statement that begins with [`readable_cte`](crate::access::readable_cte): the `columns`
/// of a [`WayRow`], and the `joins` that they need. `top` has to be there, the access list of the space of `p`.
macro_rules! way {
    (columns) => {
        "path.above, CASE WHEN top.id IN (SELECT id FROM readable) THEN space.name END AS space_name,
         (SELECT slug FROM workspaces WHERE id = $1) AS workspace"
    };
    (joins) => {
        " LEFT JOIN spaces space ON space.workspace_id = $1 AND space.id = p.space_id
          CROSS JOIN LATERAL (
            WITH RECURSIVE up AS (
              SELECT u.parent_id, u.access_list_id, u.title, 1 AS distance FROM pages u
               WHERE u.workspace_id = $1 AND u.id = p.parent_id
              UNION ALL
              SELECT u.parent_id, u.access_list_id, u.title, up.distance + 1
                FROM up JOIN pages u ON u.workspace_id = $1 AND u.id = up.parent_id
            )
            SELECT coalesce(array_agg(CASE WHEN up.access_list_id IN (SELECT id FROM readable) THEN up.title END
                                      ORDER BY up.distance DESC), '{}') AS above FROM up
          ) path"
    };
}
pub(crate) use way;

#[derive(FromRow)]
pub(crate) struct WayRow {
    /// `None` for a space that the reader cannot open.
    space_name: Option<String>,
    /// From the top down. `None` for a page that the reader cannot open.
    above: Vec<Option<String>>,
    workspace: String,
}

impl WayRow {
    /// The way to `page`, for `scope`. Nothing else writes the address of a page. Several hidden steps in a row are one: how
    /// many there are is nobody's business.
    pub(crate) fn leads_to(self, page: PageId, scope: &Scope) -> Result<Way, DbError> {
        let space = match self.space_name {
            Some(name) => PathStep::Space {
                name: decode(name)?,
            },
            None => PathStep::Hidden,
        };
        let mut path = vec![space];
        for title in self.above {
            path.push(match title {
                Some(title) => PathStep::Page {
                    title: decode(title)?,
                },
                None => PathStep::Hidden,
            });
        }
        path.dedup_by(|next, step| *next == PathStep::Hidden && *step == PathStep::Hidden);
        let workspace: WorkspaceSlug = decode(self.workspace)?;
        let (origin, workspace) = (scope.origin(), workspace.as_str());
        let url = format!("{origin}/w/{workspace}/p/{}", page.0.simple());
        Ok(Way { path, url })
    }
}
