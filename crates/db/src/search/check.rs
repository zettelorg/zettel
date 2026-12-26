//! Whether the pages that an index has found may be shown.

use std::ops::Range;

use sqlx::FromRow;
use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{PageId, SpaceId, TagId, UserId};

use super::uuids;
use crate::access::{as_reader, readable_cte};
use crate::codec::decode;
use crate::tenancy::read_all;
use crate::{Db, DbError, Scope};

/// Which pages a search is about. Those of one kind widen each other, and different kinds narrow. An empty
/// list is no filter. One that names something the reader cannot see leaves nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageFilters {
    /// Pages below these, at any depth.
    pub below: Vec<PageId>,
    pub spaces: Vec<SpaceId>,
    pub tags: Vec<TagId>,
    pub authors: Vec<UserId>,
    pub edited: Vec<Range<OffsetDateTime>>,
    pub created: Vec<Range<OffsetDateTime>>,
}

/// A page that its reader could open a moment ago, that is not in the trash, and that all filters let through.
///
/// The index has said that it may be a result. Only this says that it may be one for this reader, and nothing
/// but [`Db::confirm`] makes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirmed {
    id: PageId,
    title: String,
    names: Vec<String>,
    edited: OffsetDateTime,
    created: OffsetDateTime,
    author: Option<UserId>,
    depth: u32,
}

impl Confirmed {
    #[must_use]
    pub fn id(&self) -> PageId {
        self.id
    }

    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    /// The other names.
    #[must_use]
    pub fn names(&self) -> &[String] {
        &self.names
    }

    #[must_use]
    pub fn edited(&self) -> OffsetDateTime {
        self.edited
    }

    #[must_use]
    pub fn created(&self) -> OffsetDateTime {
        self.created
    }

    #[must_use]
    pub fn author(&self) -> Option<UserId> {
        self.author
    }

    /// How many pages are above it that the reader can open. The others do not count: their number would move
    /// the page up or down.
    #[must_use]
    pub fn depth(&self) -> u32 {
        self.depth
    }
}

#[derive(FromRow)]
struct Row {
    id: Uuid,
    title: String,
    other_names: Vec<String>,
    updated_at: OffsetDateTime,
    created_at: OffsetDateTime,
    created_by: Option<Uuid>,
    depth: i64,
}

impl TryFrom<Row> for Confirmed {
    type Error = DbError;

    fn try_from(row: Row) -> Result<Self, DbError> {
        Ok(Self {
            id: PageId(row.id),
            title: row.title,
            names: row.other_names,
            edited: row.updated_at,
            created: row.created_at,
            author: row.created_by.map(UserId),
            depth: decode(row.depth)?,
        })
    }
}

/// The ids of a filter, or `NULL` for none.
fn some<T>(of: &[T], id: impl Fn(&T) -> Uuid) -> Option<Vec<Uuid>> {
    (!of.is_empty()).then(|| of.iter().map(id).collect())
}

type Ends = Option<Vec<OffsetDateTime>>;

fn ends(of: &[Range<OffsetDateTime>]) -> (Ends, Ends) {
    let has_some = !of.is_empty();
    let starts = has_some.then(|| of.iter().map(|range| range.start).collect());
    (
        starts,
        has_some.then(|| of.iter().map(|range| range.end).collect()),
    )
}

/// Everything is asked again that the index was asked, because it may be behind.
///
/// The question whether a page is readable is asked as in `nodes!` of `tree/read.rs`, for the same reasons.
const CONFIRM: &str = concat!(
    readable_cte!(),
    ", found AS MATERIALIZED (
       SELECT p.id, p.parent_id, p.title, p.other_names, p.updated_at, p.created_at, p.created_by
         FROM pages p
        WHERE p.workspace_id = $1 AND p.id = ANY($5) AND p.trashed_at IS NULL
          AND (p.access_list_id IN (SELECT id FROM readable)) IS TRUE
          AND ($7::uuid[] IS NULL OR p.space_id IN (
                SELECT l.space_id FROM access_lists l
                 WHERE l.workspace_id = $1 AND l.page_id IS NULL AND l.space_id = ANY($7)
                   AND l.id IN (SELECT id FROM readable)))
          AND ($8::uuid[] IS NULL OR EXISTS (
                SELECT 1 FROM property_values v
                 WHERE v.workspace_id = $1 AND v.page_id = p.id AND v.option_id = ANY($8)))
          AND ($9::uuid[] IS NULL OR p.created_by = ANY($9))
          AND ($10::timestamptz[] IS NULL OR EXISTS (
                SELECT 1 FROM unnest($10::timestamptz[], $11::timestamptz[]) AS r (first, after)
                 WHERE p.updated_at >= r.first AND p.updated_at < r.after))
          AND ($12::timestamptz[] IS NULL OR EXISTS (
                SELECT 1 FROM unnest($12::timestamptz[], $13::timestamptz[]) AS r (first, after)
                 WHERE p.created_at >= r.first AND p.created_at < r.after))
     ), above AS (
       SELECT f.id AS page, p.id, p.parent_id, p.access_list_id IN (SELECT id FROM readable) AS is_readable
         FROM found f JOIN pages p ON p.workspace_id = $1 AND p.id = f.parent_id
       UNION ALL
       SELECT a.page, p.id, p.parent_id, p.access_list_id IN (SELECT id FROM readable)
         FROM above a JOIN pages p ON p.workspace_id = $1 AND p.id = a.parent_id
     ), placed AS (
       SELECT page, count(*) FILTER (WHERE is_readable) AS depth,
              bool_or(is_readable AND id = ANY($6)) AS is_below
         FROM above GROUP BY page
     )
     SELECT f.id, f.title, f.other_names, f.updated_at, f.created_at, f.created_by,
            coalesce(placed.depth, 0) AS depth
       FROM found f LEFT JOIN placed ON placed.page = f.id
      WHERE $6::uuid[] IS NULL OR placed.is_below"
);

impl Db {
    /// Those of `pages` that may be shown to the caller now, in no order.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn confirm(
        &self,
        scope: &Scope,
        filters: &PageFilters,
        pages: &[PageId],
    ) -> Result<Vec<Confirmed>, DbError> {
        let (edited_from, edited_to) = ends(&filters.edited);
        let (created_from, created_to) = ends(&filters.created);
        let rows = as_reader::<Row>(CONFIRM, scope)
            .bind(uuids(pages))
            .bind(some(&filters.below, |page| page.0))
            .bind(some(&filters.spaces, |space| space.0))
            .bind(some(&filters.tags, |tag| tag.0))
            .bind(some(&filters.authors, |author| author.0))
            .bind(edited_from)
            .bind(edited_to)
            .bind(created_from)
            .bind(created_to);
        read_all(rows.fetch_all(&self.pool).await?)
    }
}
