//! What a result shows.

use sqlx::FromRow;
use zettel_api::{PageId, PageNode, PathStep, WorkspaceSlug};
use zettel_doc::blocks::SearchText;

use super::uuids;
use crate::access::{as_reader, readable_cte, readable_level};
use crate::codec::decode;
use crate::tree::{NodeRow, nodes};
use crate::{Db, DbError, Scope};

/// A page as its reader sees it in a list of results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundPage {
    pub node: PageNode,
    /// From the space down, without the page itself.
    pub path: Vec<PathStep>,
    /// How its text begins: see [`FoundPage::TEXT_CHARS`].
    pub text: SearchText,
    /// How the workspace is called in addresses.
    pub workspace: WorkspaceSlug,
}

impl FoundPage {
    /// How much of the text of a page is read to show some of it, in characters. What makes a snippet does
    /// not look at more.
    pub const TEXT_CHARS: usize = 65_536;
}

#[derive(FromRow)]
struct Row {
    #[sqlx(flatten)]
    node: NodeRow,
    space_name: Option<String>,
    /// From the top down. `None` for a page that the reader cannot open.
    above: Vec<Option<String>>,
    text: String,
    workspace: String,
}

impl Row {
    /// The result as `scope` sees it.
    fn seen_by(self, scope: &Scope) -> Result<FoundPage, DbError> {
        let row = self;
        Ok(FoundPage {
            path: path(row.space_name, row.above)?,
            node: row.node.seen_by(scope)?,
            text: SearchText::from_stored(row.text),
            workspace: decode(row.workspace)?,
        })
    }
}

/// Several hidden steps in a row are one: how many there are is nobody's business.
fn path(space: Option<String>, above: Vec<Option<String>>) -> Result<Vec<PathStep>, DbError> {
    let space = match space {
        Some(name) => PathStep::Space {
            name: decode(name)?,
        },
        None => PathStep::Hidden,
    };
    let mut path = vec![space];
    for title in above {
        path.push(match title {
            Some(title) => PathStep::Page {
                title: decode(title)?,
            },
            None => PathStep::Hidden,
        });
    }
    path.dedup_by(|next, step| *next == PathStep::Hidden && *step == PathStep::Hidden);
    Ok(path)
}

const SHOWN: &str = nodes!(
    ", path.above, CASE WHEN top.id IN (SELECT id FROM readable) THEN space.name END AS space_name,
       coalesce(left(body.search_text, $6), '') AS text,
       (SELECT slug FROM workspaces WHERE id = $1) AS workspace",
    "LEFT JOIN spaces space ON space.workspace_id = $1 AND space.id = p.space_id
     LEFT JOIN page_projection body ON body.workspace_id = $1 AND body.page_id = p.id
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
     ) path",
    "trashed_at IS NULL AND id = ANY($5)"
);

impl Db {
    /// Those of `pages` that the caller can read now, by id, with all that a list of results shows of them.
    ///
    /// Whoever has lost a page since it was [`confirmed`](Db::confirm) does not get it here.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn found_pages(
        &self,
        scope: &Scope,
        pages: &[PageId],
    ) -> Result<Vec<FoundPage>, DbError> {
        let chars: i32 = decode(FoundPage::TEXT_CHARS)?;
        let rows = as_reader::<Row>(SHOWN, scope)
            .bind(uuids(pages))
            .bind(chars);
        let rows = rows.fetch_all(&self.pool).await?;
        rows.into_iter().map(|row| row.seen_by(scope)).collect()
    }

    /// The whole text of a page, for one whose words stand further down than [`FoundPage::text`] goes. `None` if
    /// the caller cannot read it any more.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn text_of_page(
        &self,
        scope: &Scope,
        page: PageId,
    ) -> Result<Option<SearchText>, DbError> {
        let sql = concat!(
            readable_cte!(),
            "SELECT t.search_text FROM pages p
               JOIN page_projection t ON t.workspace_id = $1 AND t.page_id = p.id
              WHERE p.workspace_id = $1 AND p.id = $5 AND p.trashed_at IS NULL
                AND p.access_list_id IN (SELECT id FROM readable)"
        );
        let text = as_reader::<(String,)>(sql, scope).bind(page.0);
        let text = text.fetch_optional(&self.pool).await?;
        Ok(text.map(|(text,)| SearchText::from_stored(text)))
    }
}
