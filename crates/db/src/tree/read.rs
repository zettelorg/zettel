//! Reading the tree, and single pages.

use sqlx::types::time::OffsetDateTime;
use sqlx::{FromRow, PgExecutor};
use uuid::Uuid;
use zettel_api::{
    AboutPage, Page, PageId, PageKind, PageList, PageNode, PageState, PlaceNow, PublicLinksSwitch,
    SpaceId, TagId, TreePage,
};

use super::locate::placement;
use super::way::{Way, WayRow, way};
use super::{PageAccess, PageIds, part};
use crate::access::{account, as_reader, lists_on_the_way, named, readable_cte, readable_level};
use crate::codec::decode;
use crate::editor::{How, editor};
use crate::tenancy::person;
use crate::{Db, DbError, Refusal, Scope};

/// How many pages one part of the tree has.
const PART: u16 = 5000;

/// And one part of another list.
const SHORT_PART: u16 = 100;

/// A query for pages as their reader may know them: [`NodeRow`], with more columns and joins, and what
/// comes after `WHERE workspace_id = $1 AND`, up to a `LIMIT`. Its own values start at `$5`.
///
/// Three things here are for the planner, which cannot tell how much `readable` gives, nor, before the first
/// `ANALYZE`, how many pages there are:
///
/// - The pages are chosen first, by themselves. Joined with the lists in one step, 5,000 of them in the
///   order of their ids were found by comparing every page with every list, for each part of the tree.
///   `IS TRUE` keeps the question whether a page is readable from being turned into such a join.
/// - It asks with `IN (SELECT id FROM readable)` whether the space and the page above are readable, and not
///   with a join. That looks a list up in a table made once, whatever the planner expects.
/// - The level comes from [`readable_level`], for the same reason.
///
/// Whether a public link shows a page is asked of each one by the rule that is there for a single page
/// (`is_public!`). `many` with nothing but the last argument is for thousands of pages: it finds those of them that are
/// public once (`public_pages_cte!`), and looks each page up there. The tree of 5,000 pages with one public link took
/// 110 ms the first way, and takes 15 ms this way.
///
/// `chosen` in the place of the last argument begins earlier: it is the whole query for the pages. `one` is for a single
/// page: it asks about no lists but those on the way to it.
macro_rules! nodes {
    (many $which:literal) => {
        nodes!(
            read(readable_cte!()),
            public(
                concat!(", ", $crate::public::public_pages_cte!("chosen")),
                "p.id IN (SELECT id FROM public_pages)"
            ),
            "",
            "",
            $which
        )
    };
    (one $page:literal, $columns:expr, $joins:expr) => {
        nodes!(
            read(readable_cte!(among lists_on_the_way!($page))),
            public("", $crate::public::is_public!("p.id")),
            $columns,
            $joins,
            chosen(
                "SELECT * FROM pages
              WHERE workspace_id = $1 AND (access_list_id IN (SELECT id FROM readable)) IS TRUE AND id = ",
                $page
            )
        )
    };
    ($columns:expr, $joins:expr, $which:literal) => {
        nodes!(
            read(readable_cte!()),
            public("", $crate::public::is_public!("p.id")),
            $columns,
            $joins,
            $which
        )
    };
    ($columns:expr, $joins:expr, chosen $chosen:tt) => {
        nodes!(
            read(readable_cte!()),
            public("", $crate::public::is_public!("p.id")),
            $columns,
            $joins,
            chosen $chosen
        )
    };
    (read $read:tt, public $public:tt, $columns:expr, $joins:expr, $which:literal) => {
        nodes!(read $read, public $public, $columns, $joins, chosen (
            "SELECT * FROM pages
              WHERE workspace_id = $1 AND (access_list_id IN (SELECT id FROM readable)) IS TRUE AND ",
            $which
        ))
    };
    (read ($readable:expr), public ($found_once:expr, $is_public:expr), $columns:expr, $joins:expr, chosen ($($chosen:tt)+)) => {
        concat!(
            $readable,
            ", chosen AS MATERIALIZED (",
            $($chosen)+,
            ")",
            $found_once,
            "
             SELECT p.id, CASE WHEN top.id IN (SELECT id FROM readable) THEN p.space_id END AS space_id,
                    p.parent_id,
                    coalesce(above.access_list_id IN (SELECT id FROM readable), FALSE)
                      AS parent_is_readable,
                    CASE WHEN CASE WHEN p.parent_id IS NULL THEN top.id ELSE above.access_list_id END
                              IN (SELECT id FROM readable) THEN p.position END AS position,
                    EXISTS (SELECT 1 FROM databases d WHERE d.workspace_id = $1 AND d.page_id = p.id)
                      AS is_database,
                    p.title, p.other_names, p.icon, p.updated_at, ",
            $crate::access::account!("p.edited_by"),
            " AS edited_by,
                    editor.display_name AS editor_name, p.edited_via, p.edited_token,
                    ",
            readable_level!("p.access_list_id"),
            " AS level,
                    ",
            $is_public,
            " AS is_public",
            $columns,
            " FROM chosen p
              LEFT JOIN pages above ON above.workspace_id = $1 AND above.id = p.parent_id ",
            $crate::access::named!("editor", "p.edited_by"),
            " LEFT JOIN access_lists top
                ON top.workspace_id = $1 AND top.space_id = p.space_id AND top.page_id IS NULL ",
            $joins,
            " ORDER BY p.id"
        )
    };
}
pub(crate) use nodes;

/// The query of [`Db::tree_page`]: what comes after the id `$5`, which is the lowest of all for the first part, and `$6`
/// pages at most.
macro_rules! tree_part {
    () => {
        nodes!(
            many
            "trashed_at IS NULL AND id > $5
               AND NOT EXISTS (
                     SELECT 1 FROM databases d
                       JOIN pages above ON above.workspace_id = $1 AND above.id = d.page_id
                      WHERE d.workspace_id = $1 AND d.page_id = pages.parent_id
                        AND (above.access_list_id IN (SELECT id FROM readable)) IS TRUE)
             ORDER BY id LIMIT $6"
        )
    };
}

/// `parent_id` may be hidden from the reader, and `space_id` and `position` are `None` if they are.
#[derive(FromRow)]
pub(crate) struct NodeRow {
    id: Uuid,
    space_id: Option<Uuid>,
    parent_id: Option<Uuid>,
    parent_is_readable: bool,
    is_database: bool,
    position: Option<String>,
    title: String,
    other_names: Vec<String>,
    icon: Option<String>,
    level: i16,
    updated_at: OffsetDateTime,
    edited_by: Option<Uuid>,
    editor_name: Option<String>,
    edited_via: Option<String>,
    edited_token: Option<String>,
    is_public: bool,
}

impl NodeRow {
    /// The page as `scope` sees it. While the server has public links turned off, no page is public.
    pub(crate) fn seen_by(self, scope: &Scope) -> Result<PageNode, DbError> {
        let row = self;
        let names = row.other_names.into_iter().map(decode);
        let level = decode(row.level)?;
        let how = How::read(row.edited_via, row.edited_token)?;
        let place = placement(row.parent_id, row.parent_is_readable);
        let place = PlaceNow::new(place, row.space_id.map(SpaceId));
        Ok(PageNode {
            id: PageId(row.id),
            title: decode(row.title)?,
            kind: if row.is_database {
                PageKind::Database
            } else {
                PageKind::Page
            },
            parent_page_id: place.parent_page_id(),
            space_id: place.space_id(),
            in_space_id: place.in_space_id(),
            detached: place.is_detached(),
            sort_key: row.position.map(decode).transpose()?,
            other_names: names.collect::<Result<_, _>>()?,
            icon: row.icon.map(decode).transpose()?,
            level,
            updated_at: row.updated_at.into(),
            edited_by: editor(person(row.edited_by, row.editor_name)?, how, level),
            is_public: row.is_public && scope.public_links() == PublicLinksSwitch::On,
        })
    }
}

/// Every row as `scope` sees it.
fn seen_by(rows: Vec<NodeRow>, scope: &Scope) -> Result<Vec<PageNode>, DbError> {
    rows.into_iter().map(|row| row.seen_by(scope)).collect()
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
    #[sqlx(flatten)]
    way: WayRow,
}

/// `page` as somebody sees it now, live or in the trash, and where it is, all in one statement.
pub(super) async fn read_page(
    conn: impl PgExecutor<'_>,
    scope: &Scope,
    page: PageId,
) -> Result<Page, DbError> {
    let sql = nodes!(
        one "$5",
        concat!(
            ", p.created_at, ",
            account!("p.created_by"),
            " AS created_by, creator.display_name AS creator_name, p.trashed_at, ",
            account!("p.trashed_by"),
            " AS trashed_by, trasher.display_name AS trasher_name, ",
            way!(columns)
        ),
        concat!(
            named!("creator", "p.created_by"),
            named!("trasher", "p.trashed_by"),
            way!(joins)
        )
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
    let Way { path, url } = row.way.leads_to(page, scope)?;
    let about = AboutPage {
        state,
        created_by: person(row.created_by, row.creator_name)?,
        created_at: row.created_at.into(),
        path,
        url,
    };
    Ok(Page::new(row.node.seen_by(scope)?, about))
}

/// Those of `ids` that are live and that somebody can see now, by id.
pub(super) async fn read_nodes(
    conn: impl PgExecutor<'_>,
    scope: &Scope,
    ids: Vec<Uuid>,
) -> Result<Vec<PageNode>, DbError> {
    let sql = nodes!("", "", "trashed_at IS NULL AND id = ANY($5)");
    let rows = as_reader::<NodeRow>(sql, scope).bind(ids);
    seen_by(rows.fetch_all(conn).await?, scope)
}

/// The live pages with a tag, by id: a part of them, as `Db::tagged_pages` answers with it.
///
/// It goes through the pages with the tag in the order of their ids, and stops when it has enough. The two
/// `OFFSET 0` keep the planner to that, or it may ask about every page of the workspace for a tag that is on
/// five of them. That they are of this workspace is asked last, though only its tags have a page there: asked together
/// with the tag, there is a second index that seems to answer both, and Postgres reads all values of the workspace in it.
pub(crate) async fn tagged_part(
    conn: impl PgExecutor<'_>,
    scope: &Scope,
    tag: TagId,
    after: Option<PageId>,
) -> Result<PageList, DbError> {
    let sql = nodes!(
        "",
        "",
        chosen(
            "SELECT p.* FROM (
               SELECT v.workspace_id, v.page_id FROM property_values v
                WHERE v.option_id = $5 AND v.page_id > $6
                ORDER BY v.page_id OFFSET 0
             ) tagged CROSS JOIN LATERAL (
               SELECT * FROM pages
                WHERE workspace_id = $1 AND id = tagged.page_id AND trashed_at IS NULL
                  AND (access_list_id IN (SELECT id FROM readable)) IS TRUE OFFSET 0
             ) p WHERE tagged.workspace_id = $1 ORDER BY tagged.page_id LIMIT $7"
        )
    );
    let rows = as_reader::<NodeRow>(sql, scope)
        .bind(tag.0)
        .bind(part::after(after.map(|page| page.0)))
        .bind(part::limit(SHORT_PART));
    let pages = seen_by(rows.fetch_all(conn).await?, scope)?;
    let (pages, next) = part::cut(pages, SHORT_PART, |page| page.id);
    Ok(PageList { pages, next })
}

/// The live pages that link to `page`, by id: a part of them, as `Db::backlinks` answers with it. None for
/// somebody who cannot read `page` itself any more.
///
/// See [`tagged_part`] for the shape of the query.
pub(crate) async fn linking_part(
    conn: impl PgExecutor<'_>,
    page: &PageAccess,
    after: Option<PageId>,
) -> Result<PageList, DbError> {
    let sql = nodes!(
        "",
        "",
        chosen(
            "SELECT p.* FROM (
               SELECT l.workspace_id, l.source_page_id FROM page_link l
                WHERE l.target_page_id = $5 AND l.source_page_id > $6
                  AND (SELECT target.access_list_id IN (SELECT id FROM readable) FROM pages target
                        WHERE target.workspace_id = $1 AND target.id = $5)
                ORDER BY l.source_page_id OFFSET 0
             ) linking CROSS JOIN LATERAL (
               SELECT * FROM pages
                WHERE workspace_id = $1 AND id = linking.source_page_id AND trashed_at IS NULL
                  AND (access_list_id IN (SELECT id FROM readable)) IS TRUE OFFSET 0
             ) p WHERE linking.workspace_id = $1 ORDER BY linking.source_page_id LIMIT $7"
        )
    );
    let rows = as_reader::<NodeRow>(sql, page.scope())
        .bind(page.page_id().0)
        .bind(part::after(after.map(|page| page.0)))
        .bind(part::limit(SHORT_PART));
    let pages = seen_by(rows.fetch_all(conn).await?, page.scope())?;
    let (pages, next) = part::cut(pages, SHORT_PART, |page| page.id);
    Ok(PageList { pages, next })
}

impl Db {
    /// The live pages the caller can see, by id: the first 5,000, or those that follow `after`. The rows of a
    /// database that the caller can open are not among them: there may be a hundred thousand, and
    /// [`Db::pages_by_id`] gives one that is asked for. A row of a database that the caller cannot open is
    /// here like any page below something hidden, so that leaving it out tells nothing of what is above it.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn tree_page(
        &self,
        scope: &Scope,
        after: Option<PageId>,
    ) -> Result<TreePage, DbError> {
        self.part_of_pages(tree_part!(), scope, after).await
    }

    /// Every live page the caller can see, the rows of databases too, by id: the first 5,000, or those that
    /// follow `after`. For whatever takes all of them, such as an export.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn every_page(
        &self,
        scope: &Scope,
        after: Option<PageId>,
    ) -> Result<TreePage, DbError> {
        let sql = nodes!(
            many "trashed_at IS NULL AND id > $5 ORDER BY id LIMIT $6"
        );
        self.part_of_pages(sql, scope, after).await
    }

    async fn part_of_pages(
        &self,
        sql: &'static str,
        scope: &Scope,
        after: Option<PageId>,
    ) -> Result<TreePage, DbError> {
        let rows = as_reader::<NodeRow>(sql, scope)
            .bind(part::after(after.map(|page| page.0)))
            .bind(part::limit(PART));
        let pages = seen_by(rows.fetch_all(&self.pool).await?, scope)?;
        let (pages, next) = part::cut(pages, PART, |page| page.id);
        Ok(TreePage { pages, next })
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
        let ids = ids.as_slice().iter().map(|page| page.0).collect();
        self.live_pages(scope, ids).await
    }

    /// The same for as many ids as something in this crate has found. Nobody outside names more than
    /// [`PageIds`] holds.
    pub(crate) async fn live_pages(
        &self,
        scope: &Scope,
        ids: Vec<Uuid>,
    ) -> Result<Vec<PageNode>, DbError> {
        read_nodes(&self.pool, scope, ids).await
    }

    /// A page as its reader sees it now, also when it is in the trash.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_PAGE`] if they lost their access since. Otherwise fails if the query fails.
    pub async fn page(&self, access: &PageAccess) -> Result<Page, DbError> {
        read_page(&self.pool, access.scope(), access.page_id()).await
    }

    /// The same for whoever asks for nothing but the page: whether they can see it is asked with it.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_PAGE`] if there is no such page or the caller cannot see it. Otherwise fails if the query fails.
    pub async fn page_for(&self, scope: &Scope, page: PageId) -> Result<Page, DbError> {
        read_page(&self.pool, scope, page).await
    }
}

#[cfg(test)]
#[path = "read_tests.rs"]
mod tests;
