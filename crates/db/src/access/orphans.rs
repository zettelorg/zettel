//! Content that nobody has full access to any more, and how an admin takes it over.
//!
//! What counts is who could use full access: a member who is not a guest, by a grant to themselves, to a
//! group they are in, or to everyone. Somebody whose account is disabled counts, because that can be
//! undone.

use uuid::Uuid;
use zettel_api::{
    AccessLevel, AccessListId, ApiErrorCode, Grantee, OrphanPlace, OrphanedAccess, PageId, SpaceId,
    TakeoverReason, UserId, WorkspaceRole,
};

use super::grants::grant;
use crate::codec::decode;
use crate::tenancy::person;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Readers, Refusal, Scope, WorkspaceAudit};

const LAST_FULL_ACCESS: Refusal = Refusal::new(
    ApiErrorCode::LastFullAccess,
    "somebody has to keep full access",
);

/// For a list that does not exist and for one that somebody has full access to: an admin has no business
/// with either.
const NOT_ORPHANED: Refusal =
    Refusal::new(ApiErrorCode::NotFound, "there is nothing to take over here");

/// The start of a statement that asks which lists somebody has full access to: `held` has their ids.
/// `$1` is the workspace.
macro_rules! held_cte {
    () => {
        "WITH RECURSIVE held AS (
           SELECT g.access_list_id AS id FROM access_grants g
            WHERE g.workspace_id = $1 AND g.level = 40
              AND ((g.user_id IS NULL AND g.group_id IS NULL)
                OR EXISTS (SELECT 1 FROM memberships m
                            WHERE m.workspace_id = $1 AND m.user_id = g.user_id AND m.role <> 'guest')
                OR EXISTS (SELECT 1 FROM group_members gm
                             JOIN memberships m ON m.workspace_id = $1 AND m.user_id = gm.user_id
                              AND m.role <> 'guest'
                            WHERE gm.workspace_id = $1 AND gm.group_id = g.group_id))
           UNION
           SELECT l.id FROM held h
             JOIN access_lists l ON l.workspace_id = $1 AND l.inherits_from = h.id
         ) "
    };
}

/// The lists that somebody had full access to before a change.
#[derive(Debug)]
#[must_use = "`stamp` needs it after the change"]
pub(crate) struct Held(Vec<Uuid>);

/// Which lists somebody has full access to. Whatever takes a person or a group away, or makes somebody a
/// guest, asks this first and ends with [`stamp`].
pub(crate) async fn held(tx: &mut WorkspaceTx) -> Result<Held, DbError> {
    let ids = sqlx::query_scalar(concat!(held_cte!(), "SELECT id FROM held"))
        .bind(tx.scope().workspace_id().0)
        .fetch_all(tx.conn())
        .await?;
    Ok(Held(ids))
}

/// Remembers who had full access last to the lists that this change took the last one from. Those that had
/// nobody before keep the name they have. `departing` is `None` if it was more than one person.
pub(crate) async fn stamp(
    tx: &mut WorkspaceTx,
    before: Held,
    departing: Option<UserId>,
) -> Result<(), DbError> {
    sqlx::query(concat!(
        held_cte!(),
        "UPDATE access_lists l SET last_owner_id = $2
          WHERE l.workspace_id = $1 AND l.id = ANY($3)
            AND NOT EXISTS (SELECT 1 FROM held h WHERE h.id = l.id)"
    ))
    .bind(tx.scope().workspace_id().0)
    .bind(departing.map(|departing| departing.0))
    .bind(before.0)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// The lists that stand alone and that nobody has full access to. Whoever takes one over also gets every
/// list that adds to it, so those have no line of their own, and their pages are counted with it. `$2` is
/// the one list to look for, or `NULL`.
///
/// A space is there without any page too, or nobody could ever delete it. Only the empty private space of
/// somebody who is still in the workspace is left out: it is of no use to anybody else.
const ORPHANS: &str = concat!(
    held_cte!(),
    ", orphan AS (
       SELECT l.id, l.page_id, l.space_id, l.last_owner_id FROM access_lists l
        WHERE l.workspace_id = $1 AND l.inherits_from IS NULL AND ($2::uuid IS NULL OR l.id = $2)
          AND l.deleted_at IS NULL
          AND NOT EXISTS (SELECT 1 FROM held h WHERE h.id = l.id)
     ), covered AS (
       SELECT id AS orphan_id, id FROM orphan
       UNION ALL
       SELECT c.orphan_id, l.id FROM covered c
         JOIN access_lists l ON l.workspace_id = $1 AND l.inherits_from = c.id
     ), counted AS (
       SELECT c.orphan_id, count(*) AS pages FROM covered c
         JOIN pages p ON p.workspace_id = $1 AND p.access_list_id = c.id
        GROUP BY c.orphan_id
     )
     SELECT o.id, o.page_id, o.space_id, u.id AS last_owner_id, u.display_name AS last_owner_name,
            coalesce(c.pages, 0) AS pages
       FROM orphan o
       JOIN spaces s ON s.workspace_id = $1 AND s.id = o.space_id
       LEFT JOIN counted c ON c.orphan_id = o.id
       LEFT JOIN users u ON u.id = o.last_owner_id
      WHERE c.pages > 0 OR s.owner_id IS NULL
      ORDER BY o.id"
);

#[derive(sqlx::FromRow)]
struct OrphanRow {
    id: Uuid,
    page_id: Option<Uuid>,
    space_id: Uuid,
    last_owner_id: Option<Uuid>,
    last_owner_name: Option<String>,
    pages: i64,
}

impl TryFrom<OrphanRow> for OrphanedAccess {
    type Error = DbError;

    fn try_from(row: OrphanRow) -> Result<Self, DbError> {
        let place = match row.page_id {
            Some(page) => OrphanPlace::Page {
                page_id: PageId(page),
            },
            None => OrphanPlace::Space {
                space_id: SpaceId(row.space_id),
            },
        };
        Ok(Self {
            access_list_id: AccessListId(row.id),
            place,
            last_owner: person(row.last_owner_id, row.last_owner_name)?,
            page_count: decode(row.pages)?,
        })
    }
}

impl Db {
    /// The pages and spaces that nobody has full access to, without a title or a name.
    ///
    /// # Errors
    ///
    /// `forbidden` below admin. Otherwise fails if the query fails.
    pub async fn orphans(&self, scope: &Scope) -> Result<Vec<OrphanedAccess>, DbError> {
        scope.require(WorkspaceRole::Admin)?;
        let rows: Vec<OrphanRow> = sqlx::query_as(ORPHANS)
            .bind(scope.workspace_id().0)
            .bind(None::<Uuid>)
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(OrphanedAccess::try_from).collect()
    }

    /// Gives the caller full access to something that nobody has full access to.
    ///
    /// # Errors
    ///
    /// `forbidden` below admin, `not_found` for a list that is not among [`Db::orphans`]. Otherwise fails
    /// if a query fails.
    pub async fn take_over(
        &self,
        scope: &Scope,
        list: AccessListId,
        reason: &TakeoverReason,
    ) -> Result<(), DbError> {
        retry(|| self.take_over_once(scope, list, reason)).await
    }

    async fn take_over_once(
        &self,
        scope: &Scope,
        list: AccessListId,
        reason: &TakeoverReason,
    ) -> Result<(), DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.require(WorkspaceRole::Admin)?;
        let found: Option<OrphanRow> = sqlx::query_as(ORPHANS)
            .bind(scope.workspace_id().0)
            .bind(list.0)
            .fetch_optional(tx.conn())
            .await?;
        found.ok_or(NOT_ORPHANED)?;
        let admin = Grantee::User {
            user_id: scope.user_id(),
        };
        grant(&mut tx, list, admin, AccessLevel::Full).await?;
        sqlx::query(
            "UPDATE access_lists SET last_owner_id = NULL WHERE workspace_id = $1 AND id = $2",
        )
        .bind(scope.workspace_id().0)
        .bind(list.0)
        .execute(tx.conn())
        .await?;
        tx.audit(&WorkspaceAudit::AccessTakenOver { list, reason })
            .await?;
        tx.access_changed(Readers::People(vec![scope.user_id()]));
        tx.commit().await
    }
}

/// Refuses as [`LAST_FULL_ACCESS`] if nobody has full access to `list` now. For the end of a change to who
/// is on it, which is undone then.
pub(super) async fn require_held(tx: &mut WorkspaceTx, list: AccessListId) -> Result<(), DbError> {
    let is_held: Option<Uuid> =
        sqlx::query_scalar(concat!(held_cte!(), "SELECT id FROM held WHERE id = $2"))
            .bind(tx.scope().workspace_id().0)
            .bind(list.0)
            .fetch_optional(tx.conn())
            .await?;
    is_held.map(drop).ok_or(LAST_FULL_ACCESS.into())
}
