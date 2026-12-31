//! What the tree asks the database: one statement for each kind of list, and nothing of a page but what a line of
//! the tree says.
//!
//! What a statement costs follows what it gives, and not how much there is. The children of a page come in the
//! order of `pages_sibling_position_key`, which ends as soon as there are enough. The top pages of a space come by the
//! access lists of the space (`pages_parent`): there is no index that has them in their order without those of all
//! other workspaces between them, and by their space alone Postgres reads every page in it. Pages below something
//! hidden come by their access lists as well, because each of them has its own: with that of the page above, whoever
//! reads it could read that one too.
//!
//! Every place in a list is compared with a value that the caller sends, and never with where something is now: it can have
//! been moved. A list from its beginning is one behind a place that comes before all others.

use sqlx::{FromRow, PgConnection};
use uuid::Uuid;
use zettel_api::{
    Icon, PageId, PageKind, PageSpot, PageTitle, Placement, Position, SpaceGroup, SpaceId,
    SpaceName, SpacePlace, SubpageCount, TreeItem, TreeItemKind, TreePlace, TreeThing,
};

use super::lists::Listed;
use crate::access::{as_reader, in_order_of_spaces, readable_cte};
use crate::codec::decode;
use crate::tree::locate::placement;
use crate::tree::part;
use crate::{DbError, Scope};

/// The top pages of the space `$space` that the caller can read, in no order, after a `FROM`: `k`, with what of
/// a page the tree shows.
macro_rules! top_pages {
    ($space:literal) => {
        concat!(
            "access_lists l CROSS JOIN LATERAL (
               SELECT p.id, p.title, p.icon, p.position FROM pages p
                WHERE p.parent_id IS NULL AND p.access_list_id = l.id AND p.workspace_id = $1
                  AND p.trashed_at IS NULL OFFSET 0
             ) k
             WHERE l.workspace_id = $1 AND l.space_id = ",
            $space,
            " AND (l.id IN (SELECT id FROM readable)) IS TRUE"
        )
    };
}

/// The live pages directly below the page `$parent` that the caller can read, after a `FROM`: `k`. More conditions follow
/// after an `AND`.
macro_rules! pages_below {
    ($parent:literal) => {
        concat!(
            "pages k WHERE k.parent_id = ",
            $parent,
            " AND k.workspace_id = $1 AND k.trashed_at IS NULL
               AND (k.access_list_id IN (SELECT id FROM readable)) IS TRUE"
        )
    };
}
pub(in crate::tree) use pages_below;

/// A query for pages as lines of the tree. `$chosen` gives `(at, place, id, title, icon)` for the pages, and what
/// `$more` names as columns of `c`; they come by `at` and then by `place`. `$5` is the most that is counted, and its
/// own values start at `$6`.
macro_rules! lines {
    ($more:expr, $($chosen:expr),+) => {
        concat!(
            readable_cte!(),
            ", chosen AS MATERIALIZED (",
            $($chosen),+,
            ")
             SELECT c.at, c.place, c.id, c.title, c.icon, d.page_id IS NOT NULL AS is_database,
                    (SELECT count(*) FROM (SELECT 1 FROM ",
            pages_below!("c.id"),
            " LIMIT $5) counted)::int AS subpages",
            $more,
            " FROM chosen c
               LEFT JOIN databases d ON d.workspace_id = $1 AND d.page_id = c.id
              ORDER BY c.at, c.place"
        )
    };
}

/// The same for pages of which it is not known where they are: [`PlacedRow`]. `$place` is what they come by, and `$from`
/// gives them as `p`, up to its last join. `$which` goes on after `WHERE p.trashed_at IS NULL`.
macro_rules! placed_lines {
    ($place:literal, $from:literal, $which:literal) => {
        lines!(
            ", c.parent_id, c.parent_is_readable, c.space_id",
            "SELECT ",
            $place,
            " AS place, p.id, p.title, p.icon, p.parent_id,
                    (above.access_list_id IN (SELECT id FROM readable)) IS TRUE AS parent_is_readable,
                    CASE WHEN top.id IN (SELECT id FROM readable) THEN p.space_id END AS space_id
               FROM ",
            $from,
            " LEFT JOIN pages above ON above.workspace_id = $1 AND above.id = p.parent_id
              LEFT JOIN access_lists top
                ON top.workspace_id = $1 AND top.space_id = p.space_id AND top.page_id IS NULL
              WHERE p.trashed_at IS NULL ",
            $which
        )
    };
}

/// The live pages among `$6`, in the order of those.
const PAGES: &str = placed_lines!(
    "w.at, p.position",
    "unnest($6::uuid[]) WITH ORDINALITY AS w (id, at) JOIN pages p ON p.workspace_id = $1 AND p.id = w.id",
    "AND (p.access_list_id IN (SELECT id FROM readable)) IS TRUE"
);

/// The pages directly below each of `$6`, as many of them as `$7` says, and only those behind the position `$8`.
const BELOW: &str = lines!(
    "",
    "SELECT w.at, p.position AS place, p.id, p.title, p.icon
       FROM unnest($6::uuid[], $7::int[]) WITH ORDINALITY AS w (above, most, at)
      CROSS JOIN LATERAL (
        SELECT k.id, k.title, k.icon, k.position FROM ",
    pages_below!("w.above"),
    " AND k.position > $8 ORDER BY k.position LIMIT w.most
      ) p"
);

/// The same for the pages at the top of each of the spaces `$6`.
const AT_THE_TOP: &str = lines!(
    "",
    "SELECT w.at, p.position AS place, p.id, p.title, p.icon
       FROM unnest($6::uuid[], $7::int[]) WITH ORDINALITY AS w (above, most, at)
      CROSS JOIN LATERAL (
        SELECT k.id, k.title, k.icon, k.position FROM ",
    top_pages!("w.above"),
    " AND k.position > $8 ORDER BY k.position LIMIT w.most
      ) p"
);

/// The pages that the caller can read in something that they cannot open, a page or a space, by id: those behind
/// `$7`, `$8` of them, and only those in the space `$6` if there is one.
const DETACHED: &str = placed_lines!(
    "1::bigint AS at, p.id::text COLLATE \"C\"",
    "access_lists l JOIN pages p ON p.workspace_id = $1 AND p.id = l.page_id",
    "AND l.workspace_id = $1 AND l.page_id IS NOT NULL AND (l.id IN (SELECT id FROM readable)) IS TRUE
        AND (coalesce(above.access_list_id, top.id) IN (SELECT id FROM readable)) IS NOT TRUE
        AND ($6::uuid IS NULL OR p.space_id = $6) AND p.id > $7
      ORDER BY p.id LIMIT $8"
);

/// The spaces that the caller can open, in their order, each with how many pages are at its top. `$which` is one
/// more condition on `s`, after an `AND`, and `$6` how many.
macro_rules! spaces {
    ($($which:expr),+) => {
        concat!(
            readable_cte!(),
            "SELECT s.id, s.name, s.icon, s.kind = 'private' AS is_private, s.position,
                    (SELECT count(*) FROM (SELECT 1 FROM ",
            top_pages!("s.id"),
            " LIMIT $5) counted)::int AS subpages
               FROM (
                 SELECT s.id, s.name, s.icon, s.kind, s.position FROM spaces s
                   JOIN access_lists dl
                     ON dl.workspace_id = $1 AND dl.space_id = s.id AND dl.page_id IS NULL
                  WHERE s.workspace_id = $1 AND (dl.id IN (SELECT id FROM readable)) IS TRUE AND ",
            $($which),+,
            " ORDER BY ",
            in_order_of_spaces!("s"),
            " LIMIT $6
               ) s
              ORDER BY ",
            in_order_of_spaces!("s")
        )
    };
}

/// The one with the id `$7`.
const ONE_SPACE: &str = spaces!("s.id = $7");

/// Those behind a place: `$7` whether that is among the private ones, `$8` the position and `$9` the id.
const SPACES: &str = spaces!("(", in_order_of_spaces!("s"), ") > ($7, $8, $9)");

/// Before every position, because none is empty.
const FIRST: &str = "";

#[derive(FromRow)]
struct PageRow {
    /// Which of those that were asked for it is, or is below, from 1.
    at: i64,
    /// Where it is in its list.
    place: String,
    id: Uuid,
    title: String,
    icon: Option<String>,
    is_database: bool,
    subpages: i32,
}

/// A page with where it is, as its reader may know it.
#[derive(FromRow)]
struct PlacedRow {
    #[sqlx(flatten)]
    page: PageRow,
    parent_id: Option<Uuid>,
    parent_is_readable: bool,
    /// `None` if the reader cannot open the space.
    space_id: Option<Uuid>,
}

#[derive(FromRow)]
struct SpaceRow {
    id: Uuid,
    name: String,
    icon: Option<String>,
    is_private: bool,
    position: String,
    subpages: i32,
}

/// A page as the tree shows it, before it is known where.
#[derive(Debug, Clone)]
pub(super) struct PageLine {
    kind: PageKind,
    id: PageId,
    title: PageTitle,
    icon: Option<Icon>,
    subpages: SubpageCount,
}

/// A page in something that was asked for.
#[derive(Debug, Clone)]
pub(super) struct LineIn {
    /// The number of its parent among those, from 0.
    pub(super) parent: usize,
    pub(super) position: Position,
    pub(super) page: PageLine,
}

pub(in crate::tree) fn count(stored: i32) -> Result<SubpageCount, DbError> {
    decode(decode::<_, u16>(stored)?)
}

/// The most that is counted, for `$5`.
pub(in crate::tree) fn most_counted() -> i32 {
    SubpageCount::MAX.get().into()
}

impl TryFrom<PageRow> for PageLine {
    type Error = DbError;

    fn try_from(row: PageRow) -> Result<Self, DbError> {
        Ok(Self {
            kind: if row.is_database {
                PageKind::Database
            } else {
                PageKind::Page
            },
            id: PageId(row.id),
            title: decode(row.title)?,
            icon: row.icon.map(decode).transpose()?,
            subpages: count(row.subpages)?,
        })
    }
}

impl TryFrom<PageRow> for LineIn {
    type Error = DbError;

    fn try_from(mut row: PageRow) -> Result<Self, DbError> {
        Ok(Self {
            parent: decode(row.at - 1)?,
            position: decode(std::mem::take(&mut row.place))?,
            page: row.try_into()?,
        })
    }
}

impl PageLine {
    pub(super) fn at(self, spot: PageSpot) -> TreeItem {
        let thing = TreeThing::Page {
            id: self.id,
            kind: self.kind,
            spot,
        };
        TreeItem::new(thing, self.title, self.icon, self.subpages)
    }

    #[cfg(test)]
    pub(super) fn plain(title: &str, kind: PageKind, subpages: SubpageCount) -> Self {
        Self {
            kind,
            id: PageId::generate(),
            title: PageTitle::nearest(title),
            icon: None,
            subpages,
        }
    }
}

/// On the first level.
impl TryFrom<PlacedRow> for TreeItem {
    type Error = DbError;

    fn try_from(row: PlacedRow) -> Result<Self, DbError> {
        let space_id = row.space_id.map(SpaceId);
        let depth = 0;
        let spot = match (placement(row.parent_id, row.parent_is_readable), space_id) {
            (Placement::Root, Some(space_id)) => PageSpot::Top { space_id, depth },
            (Placement::Child { parent_id }, _) => PageSpot::Below {
                parent_page_id: parent_id,
                space_id,
                depth,
            },
            (Placement::Root, None) | (Placement::Detached, _) => PageSpot::Detached { space_id },
        };
        Ok(PageLine::try_from(row.page)?.at(spot))
    }
}

impl TryFrom<SpaceRow> for Listed {
    type Error = DbError;

    fn try_from(row: SpaceRow) -> Result<Self, DbError> {
        let id = SpaceId(row.id);
        let name: SpaceName = decode(row.name)?;
        let icon = row.icon.map(decode).transpose()?;
        let title = PageTitle::nearest(name.as_str());
        Ok(Self {
            item: TreeItem::new(TreeThing::Space(id), title, icon, count(row.subpages)?),
            place: TreePlace::Space(SpacePlace {
                group: if row.is_private {
                    SpaceGroup::Private
                } else {
                    SpaceGroup::Team
                },
                position: decode(row.position)?,
                id,
            }),
        })
    }
}

/// What pages are asked for: the pages below some others, or at the top of some spaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum In {
    Pages,
    Spaces,
}

impl From<TreeItemKind> for In {
    fn from(kind: TreeItemKind) -> Self {
        match kind {
            TreeItemKind::Space => Self::Spaces,
            TreeItemKind::Page | TreeItemKind::Database => Self::Pages,
        }
    }
}

/// How many pages to give of each of some parents.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Parents {
    ids: Vec<Uuid>,
    most: Vec<i32>,
}

impl Parents {
    pub(super) fn one(id: Uuid, most: u16) -> Self {
        let mut parents = Self::default();
        parents.push(id, most);
        parents
    }

    pub(super) fn push(&mut self, id: Uuid, most: u16) {
        self.ids.push(id);
        self.most.push(most.into());
    }

    #[cfg(test)]
    pub(super) fn whole(items: &[&TreeItem]) -> Self {
        let mut parents = Self::default();
        for item in items {
            parents.push(item.id().0, item.subpages().get());
        }
        parents
    }
}

/// What one caller sees at one moment.
#[derive(Debug)]
pub(super) struct Look<'a> {
    scope: &'a Scope,
    conn: &'a mut PgConnection,
}

impl<'a> Look<'a> {
    pub(super) fn new(scope: &'a Scope, conn: &'a mut PgConnection) -> Self {
        Self { scope, conn }
    }

    /// The pages directly in `parents`. Only those behind a position, if there is one.
    pub(super) async fn lines_in(
        &mut self,
        kind: In,
        parents: &Parents,
        behind: Option<Position>,
    ) -> Result<Vec<LineIn>, DbError> {
        if parents.ids.is_empty() {
            return Ok(Vec::new());
        }
        let sql = match kind {
            In::Pages => BELOW,
            In::Spaces => AT_THE_TOP,
        };
        let rows = as_reader::<PageRow>(sql, self.scope)
            .bind(most_counted())
            .bind(parents.ids.clone())
            .bind(parents.most.clone())
            .bind(behind.map_or_else(|| FIRST.to_owned(), String::from));
        let rows = rows.fetch_all(&mut *self.conn).await?.into_iter();
        rows.map(LineIn::try_from).collect()
    }

    /// Pages in something that the caller cannot open.
    pub(super) async fn detached(
        &mut self,
        space_id: Option<SpaceId>,
        behind: Option<PageId>,
        most: u16,
    ) -> Result<Vec<Listed>, DbError> {
        let rows = as_reader::<PlacedRow>(DETACHED, self.scope)
            .bind(most_counted())
            .bind(space_id.map(|space| space.0))
            .bind(part::after(behind.map(|page| page.0)))
            .bind(i32::from(most));
        let rows = rows.fetch_all(&mut *self.conn).await?.into_iter();
        let listed = rows.map(|row| {
            let id = PageId(row.page.id);
            Ok(Listed {
                item: row.try_into()?,
                place: TreePlace::Detached { space_id, id },
            })
        });
        listed.collect()
    }

    /// Those of some pages that are live and that the caller can open, in the order that was asked for.
    pub(super) async fn pages(&mut self, ids: Vec<PageId>) -> Result<Vec<TreeItem>, DbError> {
        let ids: Vec<Uuid> = ids.into_iter().map(|page| page.0).collect();
        let rows = as_reader::<PlacedRow>(PAGES, self.scope)
            .bind(most_counted())
            .bind(ids);
        let rows = rows.fetch_all(&mut *self.conn).await?.into_iter();
        rows.map(TreeItem::try_from).collect()
    }

    /// A space, if the caller can open it.
    pub(super) async fn space(&mut self, space: SpaceId) -> Result<Option<TreeItem>, DbError> {
        let row = as_reader::<SpaceRow>(ONE_SPACE, self.scope)
            .bind(most_counted())
            .bind(1_i32)
            .bind(space.0);
        let row = row.fetch_optional(&mut *self.conn).await?;
        let listed = row.map(Listed::try_from).transpose()?;
        Ok(listed.map(|listed| listed.item))
    }

    /// The spaces that the caller can open, or those behind one of them.
    pub(super) async fn spaces(
        &mut self,
        behind: Option<SpacePlace>,
        most: u16,
    ) -> Result<Vec<Listed>, DbError> {
        let (is_private, position, id) = match behind {
            None => (false, FIRST.to_owned(), Uuid::nil()),
            Some(place) => {
                let is_private = match place.group {
                    SpaceGroup::Team => false,
                    SpaceGroup::Private => true,
                };
                (is_private, place.position.into(), place.id.0)
            }
        };
        let rows = as_reader::<SpaceRow>(SPACES, self.scope)
            .bind(most_counted())
            .bind(i32::from(most))
            .bind(is_private)
            .bind(position)
            .bind(id);
        let rows = rows.fetch_all(&mut *self.conn).await?.into_iter();
        rows.map(Listed::try_from).collect()
    }
}
