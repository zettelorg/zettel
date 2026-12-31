//! What a result shows.

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{PageId, PageNode};
use zettel_doc::blocks::SearchText;

use super::uuids;
use crate::access::{as_reader, readable_cte, readable_level};
use crate::codec::decode;
use crate::comments::{TO_READ_COMMENTS, plain_text, readable_comments};
use crate::tree::{NodeRow, Way, WayRow, nodes, way};
use crate::{Db, DbError, Scope};

/// A page as its reader sees it in a list of results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundPage {
    pub node: PageNode,
    pub way: Way,
    /// How its text begins: see [`FoundPage::TEXT_CHARS`].
    pub text: SearchText,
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
    #[sqlx(flatten)]
    way: WayRow,
    text: String,
}

impl Row {
    /// The result as `scope` sees it.
    fn seen_by(self, scope: &Scope) -> Result<FoundPage, DbError> {
        let row = self;
        let node = row.node.seen_by(scope)?;
        Ok(FoundPage {
            way: row.way.leads_to(node.id, scope)?,
            node,
            text: SearchText::from_stored(row.text),
        })
    }
}

const SHOWN: &str = nodes!(
    concat!(
        ", ",
        way!(columns),
        ", coalesce(left(body.search_text, $6), '') AS text"
    ),
    concat!(
        "LEFT JOIN page_projection body ON body.workspace_id = $1 AND body.page_id = p.id",
        way!(joins)
    ),
    "trashed_at IS NULL AND id = ANY($5)"
);

impl Db {
    /// What people say about these pages, as plain text, page by page in the order of the threads. Nothing of a page that
    /// the caller cannot read now.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn said_about(
        &self,
        scope: &Scope,
        pages: &[PageId],
    ) -> Result<Vec<(PageId, String)>, DbError> {
        let sql = concat!(
            readable_cte!(),
            "SELECT t.page_id, c.body::text FROM ",
            readable_comments!("$6"),
            " WHERE p.id = ANY($5) AND p.trashed_at IS NULL ORDER BY t.page_id, t.id, c.id"
        );
        let said = as_reader::<(Uuid, String)>(sql, scope)
            .bind(uuids(pages))
            .bind(TO_READ_COMMENTS.as_i16());
        let said = said.fetch_all(&self.pool).await?.into_iter();
        Ok(said
            .filter_map(|(page, body)| Some((PageId(page), plain_text(&body)?)))
            .collect())
    }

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
