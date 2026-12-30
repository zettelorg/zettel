//! The trash: what is in it, how pages get there, and how they come back.

use std::collections::BTreeSet;

use sqlx::FromRow;
use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    AccessLevel, ApiErrorCode, MovedPage, PageId, PageRestore, RestorePlace, TrashCursor,
    TrashPages, TrashPart, TrashedPage,
};

use super::announce::{announce_gone, announce_new, with_lists};
use super::moves::{Relocated, relocate};
use super::read::read_page;
use super::{LivePage, PageInTrash, part};
use crate::access::{account, as_reader, named, readable_cte, readable_level};
use crate::codec::decode;
use crate::public::Publicity;
use crate::tenancy::{person, read_all};
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Refusal, Scope};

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

/// `can_go_back`: what it was in is not in the trash. The partial index on `trash_root_id` serves this, and
/// a page has a root exactly if it is in the trash. No index has the trash by time, so each part looks at all of it, and `$5`
/// may be `NULL`: a value for the first part would spare nothing.
const TRASH: &str = concat!(
    readable_cte!(),
    "SELECT p.id, p.title, p.icon, ",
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
        AND (p.trash_root_id = p.id OR above.id IS NULL
             OR above.access_list_id NOT IN (SELECT id FROM readable))
        AND ($5::timestamptz IS NULL OR p.trashed_at < $5 OR (p.trashed_at = $5 AND p.id > $6))
      ORDER BY p.trashed_at DESC, p.id LIMIT $7"
);

/// How many pages one part of the trash has.
const PART: u16 = 500;

#[derive(FromRow)]
struct TrashRow {
    id: Uuid,
    title: String,
    icon: Option<String>,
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
            at: row.trashed_at.into(),
            by: person(row.trashed_by, row.trasher_name)?,
            level,
            restore,
        })
    }
}

/// Pages to put in the trash together, of which none is below another one: that one goes along with it, and
/// comes back with it.
#[derive(Debug)]
pub(crate) struct Tops(Vec<LivePage>);

impl Tops {
    /// Those of `pages` that are not below another one of them.
    pub(crate) async fn of(tx: &mut WorkspaceTx, pages: Vec<LivePage>) -> Result<Self, DbError> {
        let ids: Vec<Uuid> = pages.iter().map(|page| page.page_id().0).collect();
        let below: Vec<Uuid> = sqlx::query_scalar(
            "WITH RECURSIVE up AS (
               SELECT p.id AS page, p.parent_id FROM pages p WHERE p.workspace_id = $1 AND p.id = ANY($2)
               UNION ALL
               SELECT up.page, p.parent_id FROM up
                CROSS JOIN LATERAL (SELECT parent_id FROM pages
                                     WHERE workspace_id = $1 AND id = up.parent_id OFFSET 0) p
             )
             SELECT DISTINCT page FROM up WHERE parent_id = ANY($2)",
        )
        .bind(tx.scope().workspace_id().0)
        .bind(ids)
        .fetch_all(tx.conn())
        .await?;
        let is_top = |page: &LivePage| !below.contains(&page.page_id().0);
        Ok(Self(pages.into_iter().filter(is_top).collect()))
    }

    /// Puts them in the trash, each with every live page below it, also those that the caller cannot see.
    /// Pages below that are in the trash already stay what they are: somebody put them there before.
    pub(crate) async fn trash(self, tx: &mut WorkspaceTx) -> Result<(), DbError> {
        for page in &self.0 {
            page.belongs_to(tx)?;
        }
        let scope = tx.scope().clone();
        let roots: Vec<Uuid> = self.0.iter().map(|page| page.page_id().0).collect();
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

impl PageInTrash {
    /// Takes the page out of the trash where it is, with what went there together with it. No access list
    /// changes, so the caller's level still holds.
    ///
    /// What the page is in may be in the trash itself. The caller has made sure that it is not, or moves
    /// the page away before the commit.
    pub(crate) async fn restore(self, tx: &mut WorkspaceTx) -> Result<LivePage, DbError> {
        self.belongs_to(tx)?;
        // `IS NOT DISTINCT FROM` keeps Postgres from the index on `trash_root_id`. With statistics from
        // before the page went to the trash it expects next to nothing there, and would read everything
        // that went with it again for each page: 50,000 pages took longer than a statement may.
        let restored: Vec<(Uuid, Uuid)> = sqlx::query_as(
            "WITH RECURSIVE sub AS (
               SELECT $2::uuid AS id
               UNION ALL
               SELECT c.id FROM sub s
                 JOIN pages c ON c.workspace_id = $1 AND c.parent_id = s.id
                               AND c.trash_root_id IS NOT DISTINCT FROM $3
             )
             UPDATE pages p SET trashed_at = NULL, trash_root_id = NULL, trashed_by = NULL FROM sub
              WHERE p.workspace_id = $1 AND p.id = sub.id
             RETURNING p.id, p.access_list_id",
        )
        .bind(tx.scope().workspace_id().0)
        .bind(self.page_id().0)
        .bind(self.root().0)
        .fetch_all(tx.conn())
        .await?;
        announce_new(tx, with_lists(restored));
        Ok(LivePage {
            read_in: self.read_in,
            page_id: self.page_id,
            space_id: self.space_id,
            parent_id: self.parent_id,
            list: self.list,
            level: self.level,
        })
    }

    /// Whether the page can go back to where it was: what it was in is not in the trash. For a page that
    /// went there together with the one above it, it always is.
    async fn can_go_back(&self, tx: &mut WorkspaceTx) -> Result<bool, DbError> {
        let Some(parent) = self.parent_id() else {
            return Ok(true);
        };
        let is_live = sqlx::query_scalar(
            "SELECT trashed_at IS NULL FROM pages WHERE workspace_id = $1 AND id = $2",
        );
        let is_live = is_live.bind(tx.scope().workspace_id().0).bind(parent.0);
        Ok(is_live.fetch_one(tx.conn()).await?)
    }
}

/// Whether there are live pages below the page `$5` that the caller cannot see.
const HIDES_SOME: &str = concat!(
    readable_cte!(),
    ", sub AS (
       SELECT $5::uuid AS id, NULL::uuid AS access_list_id
       UNION ALL
       SELECT c.id, c.access_list_id FROM sub s
         JOIN pages c ON c.workspace_id = $1 AND c.parent_id = s.id AND c.trashed_at IS NULL
     ) SELECT EXISTS (SELECT 1 FROM sub WHERE access_list_id IS NOT NULL
                         AND access_list_id NOT IN (SELECT id FROM readable))"
);

/// Refuses a program that is confined to a space if there is something below the page that it cannot see: it
/// would take away pages that it knows nothing about.
async fn only_what_it_can_see(tx: &mut WorkspaceTx, page: PageId) -> Result<(), DbError> {
    let scope = tx.scope().clone();
    if !scope.is_confined() {
        return Ok(());
    }
    let hides_some = as_reader::<(bool,)>(HIDES_SOME, &scope).bind(page.0);
    match hides_some.fetch_one(tx.conn()).await? {
        (true,) => Err(Refusal::HIDDEN_BELOW.into()),
        (false,) => Ok(()),
    }
}

impl Db {
    /// What the caller can see of the trash, newest first: the first 500 pages, or those that follow
    /// `after`. That is what somebody put there, and what went along with a page that the caller cannot
    /// see.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn trash(
        &self,
        scope: &Scope,
        after: Option<TrashCursor>,
    ) -> Result<TrashPart, DbError> {
        let rows = as_reader::<TrashRow>(TRASH, scope)
            .bind(after.map(|place| OffsetDateTime::from(place.at())))
            .bind(after.map(|place| place.page_id().0))
            .bind(part::limit(PART));
        let pages: Vec<TrashedPage> = read_all(rows.fetch_all(&self.pool).await?)?;
        let (pages, next) = part::cut(pages, PART, |page| TrashCursor::after(page.at, page.id));
        Ok(TrashPart { pages, next })
    }

    /// Puts a page and everything below it in the trash.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `edit`. `forbidden` for a program that is confined
    /// to a space and cannot see all of these pages. Otherwise fails if a query fails.
    pub async fn trash_page(&self, scope: &Scope, page: PageId) -> Result<(), DbError> {
        let page = [page];
        retry(|| self.trash_once(scope, &page)).await
    }

    /// Puts several pages and everything below them in the trash: all of them, or none.
    ///
    /// # Errors
    ///
    /// As for [`Db::trash_page`], for whichever of them it is.
    pub async fn trash_pages(&self, scope: &Scope, pages: &TrashPages) -> Result<(), DbError> {
        retry(|| self.trash_once(scope, &pages.page_ids)).await
    }

    async fn trash_once(&self, scope: &Scope, pages: &[PageId]) -> Result<(), DbError> {
        let mut tx = self.write_in(scope).await?;
        let mut live = Vec::new();
        // Whoever names a page twice means it once.
        for page in pages.iter().copied().collect::<BTreeSet<_>>() {
            live.push(tx.live_page(page, AccessLevel::Edit).await?);
        }
        let tops = Tops::of(&mut tx, live).await?;
        for page in &tops.0 {
            only_what_it_can_see(&mut tx, page.page_id()).await?;
        }
        tops.trash(&mut tx).await?;
        tx.commit().await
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
        let trashed = tx.page_in_trash(page, AccessLevel::Edit).await?;
        let Relocated { readers, was } = match *to {
            PageRestore::Original => {
                if !trashed.can_go_back(&mut tx).await? {
                    return Err(Refusal::PARENT_TRASHED.into());
                }
                trashed.restore(&mut tx).await?;
                // A link was made while it was in the trash, or ended there. Whoever may take it out may say this.
                let before = Publicity::NotPublic;
                tx.agree_to_publish(page, before, AccessLevel::Full).await?;
                // Nobody has another access to it, and it is where it was.
                Relocated {
                    readers: None,
                    was: None,
                }
            }
            PageRestore::Into(to) => {
                let live = trashed.restore(&mut tx).await?;
                relocate(&mut tx, live, &to, Publicity::NotPublic).await?
            }
        };
        let restored = read_page(tx.conn(), scope, page).await?;
        tx.commit().await?;
        Ok(MovedPage::new(restored, readers, was))
    }
}
