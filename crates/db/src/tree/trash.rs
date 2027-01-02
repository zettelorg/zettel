//! The trash: what is in it, how pages get there, and how they come back.

use sqlx::FromRow;
use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    AccessLevel, ApiErrorCode, MovedPage, Page, PageId, PageKind, PageRestore, PartOf,
    RestorePlace, SeveralPages, SpaceId, TrashCursor, TrashPart, TrashedPage, TrashedPages, UserId,
};

use super::announce::{announce_gone, announce_new, with_lists};
use super::moves::moved_alone;
use super::read::read_page;
use super::several::{Tops, bring_back};
use super::{LivePage, PageInTrash, part};
use crate::access::{account, as_reader, named, readable_cte, readable_level};
use crate::codec::{decode, uuids};
use crate::one_of_several::all_or_none;
use crate::tenancy::{person, read_all};
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Named, Refusal, Scope};

impl Refusal {
    /// For a page that cannot go back to where it was. It says no more than the list of the trash.
    pub(crate) const PARENT_TRASHED: Self = Self::new(
        ApiErrorCode::ParentTrashed,
        "this page was in one that is in the trash: choose another place, for example with `parent_page_id`",
    );

    /// For a program that may only go into one space, without its restricted pages.
    pub(crate) const HIDDEN_BELOW: Self = Self::new(
        ApiErrorCode::Forbidden,
        "there are some pages below this one that this token cannot see",
    );
}

/// The lines of the trash for its reader, a [`TrashRow`] each: `$which` of the pages in it, and in which order. Its own
/// values start at `$5`. `can_go_back`: what it was in is not in the trash.
macro_rules! trash_lines {
    ($which:literal) => {
        concat!(
            readable_cte!(),
            "SELECT p.id, p.title, p.icon,
                    EXISTS (SELECT 1 FROM databases d WHERE d.workspace_id = $1 AND d.page_id = p.id)
                      AS is_database, ",
            readable_level!("p.access_list_id"),
            " AS level, p.trashed_at, ",
            account!("p.trashed_by"),
            " AS trashed_by,
                    trasher.display_name AS trasher_name,
                    above.trashed_at IS NULL AS can_go_back
               FROM pages p
               LEFT JOIN pages above ON above.workspace_id = $1 AND above.id = p.parent_id ",
            named!("trasher", "p.trashed_by"),
            " WHERE p.workspace_id = $1 AND p.trash_root_id IS NOT NULL
                AND (p.access_list_id IN (SELECT id FROM readable)) IS TRUE
                AND ",
            $which
        )
    };
}

/// The partial index on `trash_root_id` serves this, and a page has a root exactly if it is in the trash. No index has the
/// trash by time, so each part looks at all of it, and `$5` may be `NULL`: a value for the first part would spare nothing.
const TRASH: &str = trash_lines!(
    "(p.trash_root_id = p.id OR above.id IS NULL
        OR above.access_list_id NOT IN (SELECT id FROM readable))
     AND ($5::timestamptz IS NULL OR p.trashed_at < $5 OR (p.trashed_at = $5 AND p.id > $6))
   ORDER BY p.trashed_at DESC, p.id LIMIT $7"
);

/// Those of the pages `$5` that are in the trash, in the order of that list.
const JUST_TRASHED: &str = trash_lines!("p.id = ANY($5) ORDER BY array_position($5::uuid[], p.id)");

#[derive(FromRow)]
struct TrashRow {
    id: Uuid,
    title: String,
    icon: Option<String>,
    is_database: bool,
    level: i16,
    trashed_at: OffsetDateTime,
    trashed_by: Option<Uuid>,
    trasher_name: Option<String>,
    can_go_back: bool,
}

impl TryFrom<TrashRow> for TrashedPage {
    type Error = DbError;

    fn try_from(row: TrashRow) -> Result<Self, DbError> {
        let level: AccessLevel = decode(row.level)?;
        let restore = if level < AccessLevel::Edit {
            RestorePlace::NotAllowed
        } else if row.can_go_back {
            RestorePlace::Original
        } else {
            RestorePlace::Choose
        };
        Ok(Self {
            id: PageId(row.id),
            title: decode(row.title)?,
            icon: row.icon.map(decode).transpose()?,
            kind: PageKind::new(row.is_database),
            at: row.trashed_at.into(),
            by: person(row.trashed_by, row.trasher_name)?,
            level,
            restore,
        })
    }
}

impl Tops {
    /// Puts them in the trash, each with every live page below it, also those that the caller cannot see.
    /// Pages below that are in the trash already stay what they are: somebody put them there before.
    pub(crate) async fn trash(self, tx: &mut WorkspaceTx) -> Result<(), DbError> {
        for page in &self.pages {
            page.belongs_to(tx)?;
        }
        let scope = tx.scope().clone();
        let roots: Vec<Uuid> = self.pages.iter().map(|page| page.page_id().0).collect();
        let trashed: Vec<(Uuid, Uuid)> = sqlx::query_as(
            "WITH RECURSIVE sub AS (
               SELECT root AS id, root FROM unnest($2::uuid[]) AS root
               UNION ALL
               SELECT c.id, s.root FROM sub s
                 JOIN pages c ON c.workspace_id = $1 AND c.parent_id = s.id AND c.trashed_at IS NULL
             )
             UPDATE pages p SET trashed_at = now(), trash_root_id = sub.root, trashed_by = $3 FROM sub
              WHERE p.workspace_id = $1 AND p.id = sub.id AND p.trashed_at IS NULL
             RETURNING p.id, p.access_list_id",
        )
        .bind(scope.workspace_id().0)
        .bind(roots)
        .bind(scope.user_id().0)
        .fetch_all(tx.conn())
        .await?;
        announce_gone(tx, with_lists(trashed));
        Ok(())
    }
}

/// Puts all of a space in the trash that nobody but `owner` can open, each page with what is below it. A page that they
/// shared with somebody stays where it is, and so does what it is in. Only the access lists say so: that a link shows a page
/// to anybody makes it nobody's work.
pub(crate) async fn trash_unshared(
    tx: &mut WorkspaceTx,
    space: SpaceId,
    owner: UserId,
) -> Result<(), DbError> {
    let trashed: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "WITH RECURSIVE shared AS (
           SELECT l.id FROM access_lists l
            WHERE l.workspace_id = $1 AND l.space_id = $2
              AND EXISTS (SELECT 1 FROM access_grants g WHERE g.workspace_id = $1 AND g.access_list_id = l.id
                                                          AND g.user_id IS DISTINCT FROM $3)
           UNION
           SELECT l.id FROM shared s JOIN access_lists l ON l.workspace_id = $1 AND l.inherits_from = s.id
         ), kept AS (
           SELECT p.id, p.parent_id FROM pages p
            WHERE p.workspace_id = $1 AND p.space_id = $2 AND p.trashed_at IS NULL
              AND p.access_list_id IN (SELECT id FROM shared)
           UNION
           SELECT up.id, up.parent_id FROM kept k JOIN pages up ON up.workspace_id = $1 AND up.id = k.parent_id
         ), sub AS (
           SELECT p.id, p.id AS root FROM pages p
            WHERE p.workspace_id = $1 AND p.space_id = $2 AND p.trashed_at IS NULL
              AND p.id NOT IN (SELECT id FROM kept)
              AND (p.parent_id IS NULL OR p.parent_id IN (SELECT id FROM kept))
           UNION ALL
           SELECT c.id, s.root FROM sub s
             JOIN pages c ON c.workspace_id = $1 AND c.parent_id = s.id AND c.trashed_at IS NULL
         )
         UPDATE pages p SET trashed_at = now(), trash_root_id = sub.root, trashed_by = $3 FROM sub
          WHERE p.workspace_id = $1 AND p.id = sub.id
         RETURNING p.id, p.access_list_id",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(space.0)
    .bind(owner.0)
    .fetch_all(tx.conn())
    .await?;
    announce_gone(tx, with_lists(trashed));
    Ok(())
}

impl PageInTrash {
    /// Takes the pages out of the trash where they are, each with what went there together with it. None of them is
    /// among what goes with another one. No access list changes, so the caller's level still holds.
    ///
    /// What a page is in may be in the trash itself. The caller has made sure that it is not, or moves
    /// the page away before the commit.
    pub(super) async fn restore_all(
        pages: Vec<Self>,
        tx: &mut WorkspaceTx,
    ) -> Result<Vec<LivePage>, DbError> {
        for page in &pages {
            page.belongs_to(tx)?;
        }
        // `IS NOT DISTINCT FROM` keeps Postgres from the index on `trash_root_id`. With statistics from
        // before the page went to the trash it expects next to nothing there, and would read everything
        // that went with it again for each page: 50,000 pages took longer than a statement may.
        let restored: Vec<(Uuid, Uuid)> = sqlx::query_as(
            "WITH RECURSIVE sub AS (
               SELECT page.id, page.root FROM unnest($2::uuid[], $3::uuid[]) AS page (id, root)
               UNION ALL
               SELECT c.id, s.root FROM sub s
                 JOIN pages c ON c.workspace_id = $1 AND c.parent_id = s.id
                               AND c.trash_root_id IS NOT DISTINCT FROM s.root
             )
             UPDATE pages p SET trashed_at = NULL, trash_root_id = NULL, trashed_by = NULL FROM sub
              WHERE p.workspace_id = $1 AND p.id = sub.id
             RETURNING p.id, p.access_list_id",
        )
        .bind(tx.scope().workspace_id().0)
        .bind(pages.iter().map(|it| it.page_id().0).collect::<Vec<_>>())
        .bind(pages.iter().map(|it| it.root().0).collect::<Vec<_>>())
        .fetch_all(tx.conn())
        .await?;
        announce_new(tx, with_lists(restored));
        let live = pages.into_iter().map(|page| LivePage {
            read_in: page.read_in,
            page_id: page.page_id,
            space_id: page.space_id,
            parent_id: page.parent_id,
            list: page.list,
            level: page.level,
        });
        Ok(live.collect())
    }
}

/// Which of the pages `$5` have live pages below them that the caller cannot see.
const HIDE_SOME: &str = concat!(
    readable_cte!(),
    ", sub AS (
       SELECT top AS id, top, NULL::uuid AS access_list_id FROM unnest($5::uuid[]) AS top
       UNION ALL
       SELECT c.id, s.top, c.access_list_id FROM sub s
         JOIN pages c ON c.workspace_id = $1 AND c.parent_id = s.id AND c.trashed_at IS NULL
     ) SELECT DISTINCT top FROM sub WHERE access_list_id IS NOT NULL
                         AND access_list_id NOT IN (SELECT id FROM readable)"
);

/// Refuses a program that is confined to a space if there is something below the pages that it cannot see: it
/// would take away pages that it knows nothing about.
async fn only_what_it_can_see(tx: &mut WorkspaceTx, pages: &[LivePage]) -> Result<(), DbError> {
    let scope = tx.scope().clone();
    if !scope.is_confined() {
        return Ok(());
    }
    let ids: Vec<PageId> = pages.iter().map(LivePage::page_id).collect();
    let hide_some = as_reader::<(Uuid,)>(HIDE_SOME, &scope).bind(uuids(&ids));
    let hide_some = hide_some.fetch_all(tx.conn()).await?;
    let each = ids.into_iter().map(|page| (page, page));
    all_or_none(each, Named::Unfit, |page| {
        if hide_some.contains(&(page.0,)) {
            Err(Refusal::HIDDEN_BELOW.into())
        } else {
            Ok(())
        }
    })?;
    Ok(())
}

/// Pages that were just put in the trash.
struct InTrash {
    /// Each of them by itself, in the order in which they were named.
    roots: Vec<PageId>,
    /// Those that went there with one of them.
    went_along: Vec<PageId>,
}

/// Puts all of `pages` and everything below them in the trash.
async fn put_in(tx: &mut WorkspaceTx, pages: &SeveralPages) -> Result<InTrash, DbError> {
    let live = tx.live_pages(pages.as_slice(), AccessLevel::Edit).await?;
    let tops = Tops::of(tx, live).await?;
    only_what_it_can_see(tx, &tops.pages).await?;
    let roots = tops.pages.iter().map(LivePage::page_id).collect();
    let went_along = tops.went_along.clone();
    tops.trash(tx).await?;
    tx.tell_pages(pages);
    Ok(InTrash { roots, went_along })
}

impl Db {
    /// What the caller can see of the trash, newest first: a part of it. That is what somebody put there, and what went along with a page that the caller cannot
    /// see.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn trash(
        &self,
        scope: &Scope,
        wanted: PartOf<TrashPart>,
    ) -> Result<TrashPart, DbError> {
        let PartOf { after, limit } = wanted;
        let rows = as_reader::<TrashRow>(TRASH, scope)
            .bind(after.map(|place| OffsetDateTime::from(place.at())))
            .bind(after.map(|place| place.page_id().0))
            .bind(part::limit(limit));
        let pages: Vec<TrashedPage> = read_all(rows.fetch_all(&self.pool).await?)?;
        let (items, next) = part::cut(pages, limit, |page| TrashCursor::after(page.at, page.id));
        Ok(TrashPart { items, next })
    }

    /// Puts a page and everything below it in the trash. The answer is the page as it is then.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `edit`. `forbidden` for a program that is confined
    /// to a space and cannot see all of these pages. Otherwise fails if a query fails.
    pub async fn trash_page(&self, scope: &Scope, page: PageId) -> Result<Page, DbError> {
        let trashed = retry(|| self.trash_page_once(scope, page)).await;
        trashed.map_err(DbError::about_the_only_one)
    }

    async fn trash_page_once(&self, scope: &Scope, page: PageId) -> Result<Page, DbError> {
        let mut tx = self.write_in(scope).await?;
        put_in(&mut tx, &page.into()).await?;
        let trashed = read_page(tx.conn(), scope, page).await?;
        tx.commit().await?;
        Ok(trashed)
    }

    /// Puts several pages and everything below them in the trash: all of them, or none.
    ///
    /// # Errors
    ///
    /// As for [`Db::trash_page`], about all of the pages for which it is so.
    pub async fn trash_pages(
        &self,
        scope: &Scope,
        pages: &SeveralPages,
    ) -> Result<TrashedPages, DbError> {
        retry(|| self.trash_pages_once(scope, pages)).await
    }

    async fn trash_pages_once(
        &self,
        scope: &Scope,
        pages: &SeveralPages,
    ) -> Result<TrashedPages, DbError> {
        let mut tx = self.write_in(scope).await?;
        let InTrash { roots, went_along } = put_in(&mut tx, pages).await?;
        let lines = as_reader::<TrashRow>(JUST_TRASHED, scope).bind(uuids(&roots));
        let pages = read_all(lines.fetch_all(tx.conn()).await?)?;
        tx.commit().await?;
        Ok(TrashedPages { pages, went_along })
    }

    /// Takes a page out of the trash, with what went there together with it: back to where it was, or to
    /// another place. That is a move, with all that a move asks of the caller. Otherwise
    /// somebody who may only edit a page could put it in the trash and take it out in a place of their own.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::page_in_trash`, where the caller needs `edit`. `parent_trashed` if the page
    /// cannot go back to where it was, and [`Refusal::WOULD_BE_PUBLIC`] if a public link shows it there and the caller
    /// has not agreed. With another place, as for [`Db::move_page`]. Otherwise fails if a
    /// query fails.
    pub async fn restore_page(
        &self,
        scope: &Scope,
        page: PageId,
        to: &PageRestore,
    ) -> Result<MovedPage, DbError> {
        retry(|| self.restore_page_once(scope, page, to)).await
    }

    async fn restore_page_once(
        &self,
        scope: &Scope,
        page: PageId,
        to: &PageRestore,
    ) -> Result<MovedPage, DbError> {
        let mut tx = self.write_in(scope).await?;
        let back = bring_back(&mut tx, &[page], to).await;
        let back = back.map_err(DbError::about_the_only_one)?;
        let restored = read_page(tx.conn(), scope, page).await?;
        tx.commit().await?;
        Ok(moved_alone(restored, back.relocated))
    }
}
