//! Which tags there are, and on which pages.

use sqlx::{FromRow, PgExecutor};
use uuid::Uuid;
use zettel_api::{PageId, PageList, SearchText, Tag, TagId, WorkspaceId};
use zettel_text::FoldedName;

use crate::access::{as_reader, list_of, readable_cte};
use crate::codec::decode;
use crate::tenancy::read_all;
use crate::tree::tagged_part;
use crate::{Constraint, Db, DbError, PageAccess, Scope};

/// `WITH … seen AS (…)`, which has the tags that the caller may know of: all of them for a member who is no
/// guest, and for everybody else, a program for one space and the assistant among them, those on a page that
/// they can read, also if that is in the trash. A row has the
/// columns of `property_options`. Go on with a `SELECT`; its own values start at `$5`.
///
/// It goes through the pages with a tag one by one, until one of them can be read, and the two `OFFSET 0` keep Postgres to
/// that. That the values are of this workspace is asked last: asked together with the tag, it has Postgres read all
/// values of the workspace for each tag, to have both.
macro_rules! seen_tags {
    () => {
        concat!(
            $crate::access::readable_cte!(),
            ", seen AS NOT MATERIALIZED (
               SELECT o.* FROM property_options o
                 JOIN properties t ON t.workspace_id = $1 AND t.id = o.property_id AND t.role = 'tags'
                WHERE o.workspace_id = $1
                  AND ((",
            $crate::access::goes_everywhere!(),
            " AND EXISTS (SELECT 1 FROM me WHERE me.role <> 'guest'))
                       OR EXISTS (SELECT 1 FROM (
                                      SELECT v.workspace_id, v.page_id FROM property_values v
                                       WHERE v.option_id = o.id OFFSET 0) v
                                   CROSS JOIN LATERAL (
                                      SELECT 1 FROM pages p
                                       WHERE p.workspace_id = $1 AND p.id = v.page_id
                                         AND (p.access_list_id IN (SELECT id FROM readable)) IS TRUE OFFSET 0) p
                                   WHERE v.workspace_id = $1))
             ) "
        )
    };
}
pub(crate) use seen_tags;

/// What makes a value `v` of a page a tag, after a `FROM` with `property_values v`: joins that give the tag as `o`. By
/// name they come in the order of `lower(o.name), o.id`.
macro_rules! with_tag {
    () => {
        " JOIN property_options o
            ON o.workspace_id = $1 AND o.property_id = v.property_id AND o.id = v.option_id
          JOIN properties t ON t.workspace_id = $1 AND t.id = o.property_id AND t.role = 'tags' "
    };
}
pub(crate) use with_tag;

#[derive(FromRow)]
pub(super) struct TagRow {
    id: Uuid,
    name: String,
    color: String,
}

impl TryFrom<TagRow> for Tag {
    type Error = DbError;

    fn try_from(row: TagRow) -> Result<Self, DbError> {
        Ok(Self {
            id: TagId(row.id),
            name: decode(row.name)?,
            color: decode(row.color.as_str())?,
        })
    }
}

/// Fails as [`Constraint::TagUnknown`] for a tag that the caller may not know of, as for one that is not there.
pub(super) async fn knows(
    conn: impl PgExecutor<'_>,
    scope: &Scope,
    tag: TagId,
) -> Result<(), DbError> {
    let sql = concat!(seen_tags!(), "SELECT id FROM seen WHERE id = $5");
    let found: Option<(Uuid,)> = as_reader(sql, scope)
        .bind(tag.0)
        .fetch_optional(conn)
        .await?;
    found
        .map(drop)
        .ok_or_else(|| Constraint::TagUnknown.refusal().into())
}

/// The access lists of all pages that have a tag, in the trash or not.
pub(super) async fn lists_with_tag(
    conn: impl PgExecutor<'_>,
    workspace: WorkspaceId,
    tag: TagId,
) -> Result<Vec<Uuid>, DbError> {
    let lists = sqlx::query_scalar(
        "SELECT DISTINCT p.access_list_id FROM property_values v
           JOIN pages p ON p.workspace_id = $1 AND p.id = v.page_id
          WHERE v.workspace_id = $1 AND v.option_id = $2",
    );
    let lists = lists.bind(workspace.0).bind(tag.0);
    Ok(lists.fetch_all(conn).await?)
}

impl Db {
    /// The tags of the workspace, by name. A guest, and a program for one space, get those that are on a page
    /// they can read.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn tags(&self, scope: &Scope) -> Result<Vec<Tag>, DbError> {
        let sql = concat!(
            seen_tags!(),
            "SELECT id, name, color FROM seen ORDER BY lower(name), id"
        );
        let rows = as_reader::<TagRow>(sql, scope);
        read_all(rows.fetch_all(&self.pool).await?)
    }

    /// Those of [`Db::tags`] that have `part` in their name, whatever its case and its accents.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn tags_named(&self, scope: &Scope, part: &SearchText) -> Result<Vec<Tag>, DbError> {
        let part = FoldedName::of(part.as_str());
        let mut tags = self.tags(scope).await?;
        tags.retain(|tag| FoldedName::of(tag.name.as_str()).contains(&part));
        Ok(tags)
    }

    /// The live pages with a tag that the caller can see, by id: the first 100, or those that follow `after`.
    ///
    /// # Errors
    ///
    /// `not_found` for a tag that does not exist, and for one that [`Db::tags`] does not give the caller: the
    /// two must not be told apart. Otherwise fails if a query fails.
    pub async fn tagged_pages(
        &self,
        scope: &Scope,
        tag: TagId,
        after: Option<PageId>,
    ) -> Result<PageList, DbError> {
        let known = knows(&self.pool, scope, tag);
        let part = tagged_part(&self.pool, scope, tag, after);
        let ((), part) = tokio::try_join!(known, part)?;
        Ok(part)
    }

    /// The tags on a page, by name.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn tags_on_page(&self, page: &PageAccess) -> Result<Vec<Tag>, DbError> {
        // Whoever has lost the page since does not see what is on it.
        let sql = concat!(
            readable_cte!(among list_of!("$5")),
            "SELECT o.id, o.name, o.color FROM pages p
               JOIN property_values v ON v.workspace_id = $1 AND v.page_id = p.id",
            with_tag!(),
            "WHERE p.workspace_id = $1 AND p.id = $5
                AND p.access_list_id IN (SELECT id FROM readable)
              ORDER BY lower(o.name), o.id"
        );
        let rows = as_reader::<TagRow>(sql, page.scope()).bind(page.page_id().0);
        read_all(rows.fetch_all(&self.pool).await?)
    }
}
