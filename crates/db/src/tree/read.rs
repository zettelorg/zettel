//! Reading the tree, and single pages.

use sqlx::types::time::OffsetDateTime;
use sqlx::{FromRow, PgExecutor};
use uuid::Uuid;
use zettel_api::{Page, PageId, PageNode, PageState, SpaceId, TreePage};

use super::locate::placement;
use super::{PageAccess, PageIds};
use crate::access::{as_reader, readable_cte};
use crate::codec::decode;
use crate::tenancy::person;
use crate::{Db, DbError, Refusal, Scope};

/// How many pages one part of the tree has.
const PART: usize = 5000;

/// A query for pages as their reader may know them: [`NodeRow`], with more columns and joins, and what
/// comes after `WHERE p.workspace_id = $1 AND`. Its own values start at `$5`.
///
/// It asks with `IN (SELECT id FROM readable)` whether the space and the page above are readable, and
/// not with a join. Before the first `ANALYZE` Postgres would join by nested loops, and 100,000 pages
/// would take longer than a statement may.
macro_rules! nodes {
    ($columns:literal, $joins:literal, $which:literal) => {
        concat!(
            readable_cte!(),
            "SELECT p.id, CASE WHEN top.id IN (SELECT id FROM readable) THEN p.space_id END AS space_id,
                    p.parent_id,
                    coalesce(above.access_list_id IN (SELECT id FROM readable), FALSE)
                      AS parent_is_readable,
                    CASE WHEN CASE WHEN p.parent_id IS NULL THEN top.id ELSE above.access_list_id END
                              IN (SELECT id FROM readable) THEN p.position END AS position,
                    p.title, p.icon, r.level, p.updated_at",
            $columns,
            " FROM pages p JOIN readable r ON r.id = p.access_list_id
              LEFT JOIN pages above ON above.workspace_id = $1 AND above.id = p.parent_id
              LEFT JOIN access_lists top
                ON top.workspace_id = $1 AND top.space_id = p.space_id AND top.page_id IS NULL ",
            $joins,
            " WHERE p.workspace_id = $1 AND ",
            $which
        )
    };
}

/// `parent_id` may be hidden from the reader, and `space_id` and `position` are `None` if they are.
#[derive(FromRow)]
struct NodeRow {
    id: Uuid,
    space_id: Option<Uuid>,
    parent_id: Option<Uuid>,
    parent_is_readable: bool,
    position: Option<String>,
    title: String,
    icon: Option<String>,
    level: i16,
    updated_at: OffsetDateTime,
}

impl NodeRow {
    fn node(self) -> Result<PageNode, DbError> {
        Ok(PageNode {
            id: PageId(self.id),
            space_id: self.space_id.map(SpaceId),
            placement: placement(self.parent_id, self.parent_is_readable),
            position: self.position.map(decode).transpose()?,
            title: decode(self.title)?,
            icon: self.icon.map(decode).transpose()?,
            level: decode(self.level)?,
            updated_at: self.updated_at.into(),
        })
    }
}

#[derive(FromRow)]
struct FullRow {
    #[sqlx(flatten)]
    node: NodeRow,
    created_at: OffsetDateTime,
    created_by: Option<Uuid>,
    creator_name: Option<String>,
    trashed_at: Option<OffsetDateTime>,
    trashed_by: Option<Uuid>,
    trasher_name: Option<String>,
}

fn nodes(rows: Vec<NodeRow>) -> Result<Vec<PageNode>, DbError> {
    rows.into_iter().map(NodeRow::node).collect()
}

/// `page` as somebody sees it now, live or in the trash.
pub(super) async fn read_page(
    conn: impl PgExecutor<'_>,
    scope: &Scope,
    page: PageId,
) -> Result<Page, DbError> {
    let sql = nodes!(
        ", p.created_at, p.created_by, creator.display_name AS creator_name,
           p.trashed_at, p.trashed_by, trasher.display_name AS trasher_name",
        "LEFT JOIN users creator ON creator.id = p.created_by
         LEFT JOIN users trasher ON trasher.id = p.trashed_by",
        "p.id = $5"
    );
    let found = as_reader::<FullRow>(sql, scope).bind(page.0);
    let row = found.fetch_optional(conn).await?.ok_or(Refusal::NO_PAGE)?;
    let state = match row.trashed_at {
        None => PageState::Live,
        Some(at) => PageState::Trashed {
            at: at.into(),
            by: person(row.trashed_by, row.trasher_name)?,
        },
    };
    Ok(Page {
        node: row.node.node()?,
        state,
        created_by: person(row.created_by, row.creator_name)?,
        created_at: row.created_at.into(),
    })
}

impl Db {
    /// The live pages the caller can see, by id: the first 5,000, or those that follow `after`.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn tree_page(
        &self,
        scope: &Scope,
        after: Option<PageId>,
    ) -> Result<TreePage, DbError> {
        let sql = nodes!(
            "",
            "",
            "p.trashed_at IS NULL AND ($5::uuid IS NULL OR p.id > $5) ORDER BY p.id LIMIT $6"
        );
        let limit = i32::try_from(PART + 1).map_err(|error| DbError::Internal(error.into()))?;
        let rows = as_reader::<NodeRow>(sql, scope)
            .bind(after.map(|page| page.0))
            .bind(limit);
        let mut pages = nodes(rows.fetch_all(&self.pool).await?)?;
        let is_last = pages.len() <= PART;
        pages.truncate(PART);
        let last = pages.last().map(|page| page.id);
        Ok(TreePage {
            next: last.filter(|_| !is_last),
            pages,
        })
    }

    /// Those of `ids` that are live and that the caller can see, by id.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn pages_by_id(
        &self,
        scope: &Scope,
        ids: &PageIds,
    ) -> Result<Vec<PageNode>, DbError> {
        let sql = nodes!(
            "",
            "",
            "p.trashed_at IS NULL AND p.id = ANY($5) ORDER BY p.id"
        );
        let ids: Vec<Uuid> = ids.as_slice().iter().map(|page| page.0).collect();
        let rows = as_reader::<NodeRow>(sql, scope).bind(ids);
        nodes(rows.fetch_all(&self.pool).await?)
    }

    /// A page as its reader sees it now, also when it is in the trash.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_PAGE`] if they lost their access since. Otherwise fails if the query fails.
    pub async fn page(&self, access: &PageAccess) -> Result<Page, DbError> {
        read_page(&self.pool, access.scope(), access.page_id()).await
    }
}
