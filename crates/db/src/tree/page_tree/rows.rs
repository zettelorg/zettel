//! What the tree asks the database: one statement for each kind of list, and nothing of a page but what a line of
//! the tree says.
//!
//! What a statement costs follows what it gives, and not how much there is. The children of a page come in the
//! order of `pages_sibling_position_key`, which ends as soon as there are enough. The top pages of a space come by the
//! access lists of the space (`pages_parent`): there is no index that has them in their order without those of all
//! other workspaces between them, and by their space alone Postgres reads every page in it. Pages below something
//! hidden come by their access lists as well, because each of them has its own: with that of the page above, whoever
//! reads it could read that one too.

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{Icon, PageId, PageKind, PageTitle, SpaceId, SubpageCount, TreeItem};

use crate::access::{as_reader, in_order_of_spaces, readable_cte};
use crate::codec::decode;
use crate::{Db, DbError, Scope};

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

/// A query for pages as lines of the tree: [`PageRow`]. `$chosen` gives `(at, place, id, title, icon)` for the
/// pages, and they come by `at` and then by `place`. `$5` is the most that is counted, and its own values start
/// at `$6`.
///
/// The rows of a database are not counted, because they are not in the tree.
macro_rules! lines {
    ($($chosen:expr),+) => {
        concat!(
            readable_cte!(),
            ", chosen AS MATERIALIZED (",
            $($chosen),+,
            ")
             SELECT c.at, c.id, c.title, c.icon, d.page_id IS NOT NULL AS is_database,
                    CASE WHEN d.page_id IS NOT NULL THEN 0 ELSE (
                      SELECT count(*) FROM (
                        SELECT 1 FROM pages k
                         WHERE k.parent_id = c.id AND k.workspace_id = $1 AND k.trashed_at IS NULL
                           AND (k.access_list_id IN (SELECT id FROM readable)) IS TRUE LIMIT $5
                      ) counted) END::int AS subpages
               FROM chosen c
               LEFT JOIN databases d ON d.workspace_id = $1 AND d.page_id = c.id
              ORDER BY c.at, c.place"
        )
    };
}

/// A live page by its id.
const ONE: &str = lines!(
    "SELECT 1::bigint AS at, p.position AS place, p.id, p.title, p.icon FROM pages p
      WHERE p.workspace_id = $1 AND p.id = $6 AND p.trashed_at IS NULL
        AND (p.access_list_id IN (SELECT id FROM readable)) IS TRUE"
);

/// The pages directly below each of `$6`, as many of them as `$7` says, and only those behind the page `$8`.
const BELOW: &str = lines!(
    "SELECT w.at, p.position AS place, p.id, p.title, p.icon
       FROM unnest($6::uuid[], $7::int[]) WITH ORDINALITY AS w (above, most, at)
      CROSS JOIN LATERAL (
        SELECT p.id, p.title, p.icon, p.position FROM pages p
         WHERE p.parent_id = w.above AND p.workspace_id = $1 AND p.trashed_at IS NULL
           AND (p.access_list_id IN (SELECT id FROM readable)) IS TRUE
           AND p.position > coalesce(
                 (SELECT a.position FROM pages a WHERE a.workspace_id = $1 AND a.id = $8), '')
         ORDER BY p.position LIMIT w.most
      ) p
      WHERE NOT EXISTS (SELECT 1 FROM databases d WHERE d.workspace_id = $1 AND d.page_id = w.above)"
);

/// The same for the pages at the top of each of the spaces `$6`.
const AT_THE_TOP: &str = lines!(
    "SELECT w.at, p.position AS place, p.id, p.title, p.icon
       FROM unnest($6::uuid[], $7::int[]) WITH ORDINALITY AS w (above, most, at)
      CROSS JOIN LATERAL (
        SELECT k.id, k.title, k.icon, k.position FROM ",
    top_pages!("w.above"),
    " AND k.position > coalesce(
                 (SELECT a.position FROM pages a WHERE a.workspace_id = $1 AND a.id = $8), '')
         ORDER BY k.position LIMIT w.most
      ) p"
);

/// The pages that the caller can read in something that they cannot open, a page or a space, by id: those behind
/// `$7`, `$8` of them, and only those in the space `$6` if there is one.
const DETACHED: &str = lines!(
    "SELECT 1::bigint AS at, p.id::text COLLATE \"C\" AS place, p.id, p.title, p.icon
       FROM access_lists l
       JOIN pages p ON p.workspace_id = $1 AND p.id = l.page_id
       LEFT JOIN pages above ON above.workspace_id = $1 AND above.id = p.parent_id
       LEFT JOIN access_lists top
         ON p.parent_id IS NULL AND top.workspace_id = $1 AND top.space_id = p.space_id AND top.page_id IS NULL
      WHERE l.workspace_id = $1 AND l.page_id IS NOT NULL AND (l.id IN (SELECT id FROM readable)) IS TRUE
        AND (coalesce(above.access_list_id, top.id) IN (SELECT id FROM readable)) IS NOT TRUE
        AND p.trashed_at IS NULL AND ($6::uuid IS NULL OR p.space_id = $6)
        AND ($7::uuid IS NULL OR p.id > $7)
      ORDER BY p.id LIMIT $8"
);

/// The spaces that the caller can open, in their order, each with how many pages are at its top. `$which` is one
/// more condition on `s`, after an `AND`, and `$7` how many.
macro_rules! spaces {
    ($($which:expr),+) => {
        concat!(
            readable_cte!(),
            "SELECT s.id, s.name, s.icon,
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
            " LIMIT $7
               ) s
              ORDER BY ",
            in_order_of_spaces!("s")
        )
    };
}

/// The one with the id `$6`.
const ONE_SPACE: &str = spaces!("s.id = $6");

/// All of them, or those behind the space `$6`.
const SPACES: &str = spaces!(
    "($6::uuid IS NULL OR (",
    in_order_of_spaces!("s"),
    ") > (SELECT ",
    in_order_of_spaces!("s"),
    " FROM spaces s WHERE s.workspace_id = $1 AND s.id = $6))"
);

#[derive(FromRow)]
struct PageRow {
    /// Which of the parents that were asked for it is below, from 1.
    at: i64,
    id: Uuid,
    title: String,
    icon: Option<String>,
    is_database: bool,
    subpages: i32,
}

#[derive(FromRow)]
struct SpaceRow {
    id: Uuid,
    name: String,
    icon: Option<String>,
    subpages: i32,
}

/// Whether a page is where its reader can see it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Hold {
    /// They can open what it is in.
    Attached,
    /// They cannot.
    Detached,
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

fn count(stored: i32) -> Result<SubpageCount, DbError> {
    decode(decode::<_, u16>(stored)?)
}

/// The most that is counted, for `$5`.
fn most_counted() -> i32 {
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

impl PageLine {
    /// On the first level.
    fn first(self, hold: Hold) -> TreeItem {
        self.at(0, hold)
    }

    /// Directly in what the list is about, whether that is shown in this part or not.
    pub(super) fn in_the_start(self) -> TreeItem {
        self.at(1, Hold::Attached)
    }

    /// Below an item that is shown, which its reader can open.
    pub(super) fn below(self, above: &TreeItem) -> TreeItem {
        self.at(above.depth() + 1, Hold::Attached)
    }

    fn at(self, depth: u8, hold: Hold) -> TreeItem {
        let detached = hold == Hold::Detached;
        let Self {
            kind,
            id,
            title,
            icon,
            subpages,
        } = self;
        match kind {
            PageKind::Page => TreeItem::Page {
                id,
                title,
                icon,
                depth,
                subpages,
                detached,
            },
            PageKind::Database => TreeItem::Database {
                id,
                title,
                icon,
                depth,
                subpages,
                detached,
            },
        }
    }

    #[cfg(test)]
    pub(super) fn plain(title: &str, subpages: SubpageCount) -> Self {
        Self {
            kind: PageKind::Page,
            id: PageId::generate(),
            title: PageTitle::nearest(title),
            icon: None,
            subpages,
        }
    }
}

/// A space is on the first level wherever it is shown.
impl TryFrom<SpaceRow> for TreeItem {
    type Error = DbError;

    fn try_from(row: SpaceRow) -> Result<Self, DbError> {
        Ok(Self::Space {
            id: SpaceId(row.id),
            title: decode(row.name)?,
            icon: row.icon.map(decode).transpose()?,
            depth: 0,
            subpages: count(row.subpages)?,
        })
    }
}

/// What pages are asked for: the pages below some others, or at the top of some spaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum In {
    Pages,
    Spaces,
}

/// How many pages to give of each of some parents, in the order in which the answer has them.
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
    pub(super) fn of(items: &[TreeItem], most: &[u16]) -> Self {
        let mut parents = Self::default();
        for (item, most) in items.iter().zip(most) {
            parents.push(item.id().0, *most);
        }
        parents
    }
}

impl Db {
    /// The pages directly in `parents`, each with the number of its parent among them, from 0. Only those behind
    /// `after`, if there is one.
    pub(super) async fn tree_lines_in(
        &self,
        scope: &Scope,
        (kind, parents): (In, &Parents),
        after: Option<Uuid>,
    ) -> Result<Vec<(usize, PageLine)>, DbError> {
        if parents.ids.is_empty() {
            return Ok(Vec::new());
        }
        let sql = match kind {
            In::Pages => BELOW,
            In::Spaces => AT_THE_TOP,
        };
        let rows = as_reader::<PageRow>(sql, scope)
            .bind(most_counted())
            .bind(parents.ids.clone())
            .bind(parents.most.clone())
            .bind(after);
        let rows = rows.fetch_all(&self.pool).await?.into_iter();
        rows.map(|row| Ok((decode(row.at - 1)?, row.try_into()?)))
            .collect()
    }

    /// Pages in something that the caller cannot open.
    pub(super) async fn detached_lines(
        &self,
        scope: &Scope,
        space: Option<SpaceId>,
        after: Option<Uuid>,
        most: u16,
    ) -> Result<Vec<TreeItem>, DbError> {
        let rows = as_reader::<PageRow>(DETACHED, scope)
            .bind(most_counted())
            .bind(space.map(|space| space.0))
            .bind(after)
            .bind(i32::from(most));
        let rows = rows.fetch_all(&self.pool).await?.into_iter();
        rows.map(|row| Ok(PageLine::try_from(row)?.first(Hold::Detached)))
            .collect()
    }

    /// A live page as what a list is about.
    pub(super) async fn page_line(
        &self,
        scope: &Scope,
        page: PageId,
        hold: Hold,
    ) -> Result<Option<TreeItem>, DbError> {
        let row = as_reader::<PageRow>(ONE, scope)
            .bind(most_counted())
            .bind(page.0);
        let line = row.fetch_optional(&self.pool).await?;
        let line = line.map(PageLine::try_from).transpose()?;
        Ok(line.map(|line| line.first(hold)))
    }

    /// A space, if the caller can open it.
    pub(super) async fn space_line(
        &self,
        scope: &Scope,
        space: SpaceId,
    ) -> Result<Option<TreeItem>, DbError> {
        let row = as_reader::<SpaceRow>(ONE_SPACE, scope)
            .bind(most_counted())
            .bind(space.0)
            .bind(1_i32);
        let row = row.fetch_optional(&self.pool).await?;
        row.map(TreeItem::try_from).transpose()
    }

    /// The spaces that the caller can open, or those behind one of them.
    pub(super) async fn space_lines(
        &self,
        scope: &Scope,
        after: Option<Uuid>,
        most: u16,
    ) -> Result<Vec<TreeItem>, DbError> {
        let rows = as_reader::<SpaceRow>(SPACES, scope)
            .bind(most_counted())
            .bind(after)
            .bind(i32::from(most));
        let rows = rows.fetch_all(&self.pool).await?.into_iter();
        rows.map(TreeItem::try_from).collect()
    }
}
