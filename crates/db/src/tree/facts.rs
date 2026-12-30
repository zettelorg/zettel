//! What there is to say about a page beside its text, for whoever reads that.

use sqlx::FromRow;
use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    Icon, LiveOrTrashed, PageId, PageTitle, PlaceNow, SpaceId, Subpage, Subpages, TagName,
    Timestamp,
};

use super::locate::placement;
use super::page_tree::{count, most_counted, pages_below};
use super::way::{Way, WayRow, way};
use crate::access::{as_reader, readable_cte};
use crate::codec::decode;
use crate::tags::with_tag;
use crate::{Db, DbError, PageAccess, Refusal, Scope};

/// What its reader may know about a page. Nobody else is named in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageFacts {
    pub title: PageTitle,
    pub icon: Option<Icon>,
    pub state: LiveOrTrashed,
    pub edited_at: Timestamp,
    pub place: PlaceNow,
    pub way: Way,
    /// By name.
    pub tags: Vec<TagName>,
    pub subpages: Subpages,
}

#[derive(FromRow)]
struct FactsRow {
    title: String,
    icon: Option<String>,
    is_trashed: bool,
    updated_at: OffsetDateTime,
    parent_id: Option<Uuid>,
    parent_is_readable: bool,
    /// `None` for a space that the reader cannot open.
    space_id: Option<Uuid>,
    #[sqlx(flatten)]
    way: WayRow,
    tags: Vec<String>,
    /// How many pages are directly below it, up to the most that is counted.
    subpages: i32,
    /// The first of those, each with its title at the same place in the other list.
    subpage_ids: Vec<Uuid>,
    subpage_titles: Vec<String>,
}

/// The page `$5`, live or in the trash. The pages below it are counted up to `$6`, and the first `$7` are named.
///
/// It is one statement, so that what the caller can read is worked out once, and reading a page takes one connection for
/// all of it. It asks about every list of the workspace, and not among a few (`readable_cte!(among …)`): each page below
/// can have its own, and to name those is to read all pages below, of which a database has a hundred thousand.
const FACTS: &str = concat!(
    readable_cte!(),
    "SELECT p.title, p.icon, p.trashed_at IS NOT NULL AS is_trashed, p.updated_at, p.parent_id,
            coalesce(above.access_list_id IN (SELECT id FROM readable), FALSE) AS parent_is_readable,
            CASE WHEN top.id IN (SELECT id FROM readable) THEN p.space_id END AS space_id, ",
    way!(columns),
    ", ARRAY(SELECT o.name FROM property_values v",
    with_tag!(),
    "WHERE v.workspace_id = $1 AND v.page_id = p.id ORDER BY lower(o.name), o.id) AS tags,
       (SELECT count(*) FROM (SELECT 1 FROM ",
    pages_below!("p.id"),
    " LIMIT $6) counted)::int AS subpages,
       below.ids AS subpage_ids, below.titles AS subpage_titles
       FROM pages p
       LEFT JOIN pages above ON above.workspace_id = $1 AND above.id = p.parent_id
       LEFT JOIN access_lists top
         ON top.workspace_id = $1 AND top.space_id = p.space_id AND top.page_id IS NULL",
    way!(joins),
    " CROSS JOIN LATERAL (
        SELECT coalesce(array_agg(shown.id ORDER BY shown.position), '{}') AS ids,
               coalesce(array_agg(shown.title ORDER BY shown.position), '{}') AS titles
          FROM (SELECT k.id, k.title, k.position FROM ",
    pages_below!("p.id"),
    " ORDER BY k.position LIMIT $7) shown
      ) below
      WHERE p.workspace_id = $1 AND p.id = $5 AND (p.access_list_id IN (SELECT id FROM readable)) IS TRUE"
);

impl FactsRow {
    fn seen_by(self, scope: &Scope, page: PageId) -> Result<PageFacts, DbError> {
        let row = self;
        let subpages = row.subpage_ids.into_iter().zip(row.subpage_titles);
        let subpages = subpages.map(|(id, title)| {
            let (id, title) = (PageId(id), decode(title)?);
            Ok(Subpage { id, title })
        });
        Ok(PageFacts {
            title: decode(row.title)?,
            icon: row.icon.map(decode).transpose()?,
            state: if row.is_trashed {
                LiveOrTrashed::Trashed
            } else {
                LiveOrTrashed::Live
            },
            edited_at: row.updated_at.into(),
            place: PlaceNow::new(
                placement(row.parent_id, row.parent_is_readable),
                row.space_id.map(SpaceId),
            ),
            way: row.way.leads_to(page, scope)?,
            tags: row.tags.into_iter().map(decode).collect::<Result<_, _>>()?,
            subpages: Subpages {
                count: count(row.subpages)?,
                pages: subpages.collect::<Result<_, DbError>>()?,
            },
        })
    }
}

impl Db {
    /// What there is to say about a page beside its text, as its reader sees it now, also when it is in the trash. The pages
    /// below it that are in the trash are not counted.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_PAGE`] if they lost their access since. Otherwise fails if the query fails.
    pub async fn page_facts(&self, page: &PageAccess) -> Result<PageFacts, DbError> {
        let (scope, id) = (page.scope(), page.page_id());
        let found = as_reader::<FactsRow>(FACTS, scope)
            .bind(id.0)
            .bind(most_counted())
            .bind(i32::from(Subpages::MAX_SHOWN));
        let row = found.fetch_optional(&self.pool).await?;
        row.ok_or(Refusal::NO_PAGE)?.seen_by(scope, id)
    }
}
