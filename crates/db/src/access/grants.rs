//! Who is on an access list, and with which level. A list belongs to a space or to a page; what is only
//! for spaces is in `spaces.rs`.

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{
    AccessChanged, AccessLevel, AccessListId, ApiErrorCode, GrantChange, GrantWish, Grantee,
    GroupId, LevelNow, LevelSet, LevelsChange, PageId, SetGrant, SharingMode, UserId, WorkspaceId,
    WorkspaceRole,
};

use super::orphans::require_held;
use super::sharee;
use super::{
    PageList, WhoReads, as_person, chain_cte, prune_page_invites, readable_cte, readers_of,
};
use crate::codec::decode;
use crate::tenancy::{NO_GROUP, NO_MEMBER};
use crate::tree::{LivePage, relabel};
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, PageSet, Readers, Refusal, Scope, WorkspaceSignal};

const GUEST_WITH_FULL_ACCESS: Refusal =
    Refusal::new(ApiErrorCode::Conflict, "a guest cannot have full access");

const WIDER_ABOVE: Refusal = Refusal::new(
    ApiErrorCode::InheritedAccessIsWider,
    "they would keep more than this from what is above the page: restrict the page to give them less",
);

/// The two columns that say who a grant is for.
fn columns(to: Grantee) -> (Option<Uuid>, Option<Uuid>) {
    match to {
        Grantee::Everyone => (None, None),
        Grantee::User { user_id } => (Some(user_id.0), None),
        Grantee::Group { group_id } => (None, Some(group_id.0)),
    }
}

/// The other way round.
pub(super) fn grantee((user, group): (Option<Uuid>, Option<Uuid>)) -> Grantee {
    match (user, group) {
        (Some(user), _) => Grantee::User {
            user_id: UserId(user),
        },
        (None, Some(group)) => Grantee::Group {
            group_id: GroupId(group),
        },
        (None, None) => Grantee::Everyone,
    }
}

/// Everybody who is on a list.
pub(super) async fn grantees_on(
    tx: &mut WorkspaceTx,
    list: AccessListId,
) -> Result<Vec<Grantee>, DbError> {
    let sql = "SELECT user_id, group_id FROM access_grants
                WHERE workspace_id = $1 AND access_list_id = $2";
    let rows = sqlx::query_as(sql)
        .bind(tx.scope().workspace_id().0)
        .bind(list.0)
        .fetch_all(tx.conn())
        .await?;
    Ok(rows.into_iter().map(grantee).collect())
}

/// Puts somebody on a list, or changes the level they have there. `by` is who did it.
pub(super) async fn store_grant(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
    list: AccessListId,
    (to, level): (Grantee, AccessLevel),
    by: UserId,
) -> Result<(), DbError> {
    let (user, group) = columns(to);
    sqlx::query(
        "INSERT INTO access_grants (workspace_id, access_list_id, user_id, group_id, level, granted_by)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (access_list_id, user_id, group_id, workspace_id)
         DO UPDATE SET level = EXCLUDED.level, granted_by = EXCLUDED.granted_by, granted_at = now()",
    )
    .bind(workspace.0)
    .bind(list.0)
    .bind(user)
    .bind(group)
    .bind(level.as_i16())
    .bind(by.0)
    .execute(conn)
    .await?;
    Ok(())
}

/// The same in the name of whoever the transaction belongs to.
pub(super) async fn grant(
    tx: &mut WorkspaceTx,
    list: AccessListId,
    to: Grantee,
    level: AccessLevel,
) -> Result<(), DbError> {
    let (workspace, by) = (tx.scope().workspace_id(), tx.scope().user_id());
    store_grant(tx.conn(), workspace, list, (to, level), by).await
}

/// Takes somebody off a list, if they are on it.
pub(super) async fn ungrant(
    tx: &mut WorkspaceTx,
    list: AccessListId,
    from: Grantee,
) -> Result<(), DbError> {
    let (user, group) = columns(from);
    sqlx::query(
        "DELETE FROM access_grants
          WHERE workspace_id = $1 AND access_list_id = $2
            AND user_id IS NOT DISTINCT FROM $3 AND group_id IS NOT DISTINCT FROM $4",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(list.0)
    .bind(user)
    .bind(group)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Does what somebody asked for, on one list. Ask [`granted`] first.
pub(super) async fn change_grant(
    tx: &mut WorkspaceTx,
    list: AccessListId,
    wish: SetGrant,
) -> Result<(), DbError> {
    match wish.change {
        GrantChange::Set { level } => grant(tx, list, wish.grantee, level).await,
        GrantChange::Remove => ungrant(tx, list, wish.grantee).await,
    }
}

/// Finds who is meant, and refuses what [`check_grantee`] refuses. What a request asks for becomes a [`SetGrant`] only
/// here.
pub(super) async fn granted(tx: &mut WorkspaceTx, wish: &GrantWish) -> Result<SetGrant, DbError> {
    let wish = SetGrant {
        grantee: sharee::found(tx, &wish.who).await?,
        change: wish.change,
    };
    check_grantee(tx, wish).await?;
    Ok(wish)
}

/// Refuses a person or a group that is not in the workspace, whatever is to be done with them, and full
/// access for a guest, who would never have it.
async fn check_grantee(tx: &mut WorkspaceTx, wish: SetGrant) -> Result<(), DbError> {
    match wish.grantee {
        Grantee::Everyone => Ok(()),
        Grantee::User { user_id } => {
            let role = tx.role_of(user_id).await?.ok_or(NO_MEMBER)?;
            let full = GrantChange::Set {
                level: AccessLevel::Full,
            };
            if role == WorkspaceRole::Guest && wish.change == full {
                return Err(GUEST_WITH_FULL_ACCESS.into());
            }
            Ok(())
        }
        Grantee::Group { group_id } => {
            let found: Option<i32> =
                sqlx::query_scalar("SELECT 1 FROM groups WHERE workspace_id = $1 AND id = $2")
                    .bind(tx.scope().workspace_id().0)
                    .bind(group_id.0)
                    .fetch_optional(tx.conn())
                    .await?;
            found.map(drop).ok_or(NO_GROUP.into())
        }
    }
}

/// Gives a page another kind of list, and announces the pages that get another list with it.
pub(super) async fn change_mode(
    tx: &mut WorkspaceTx,
    page: &mut LivePage,
    to: SharingMode,
) -> Result<(), DbError> {
    page.belongs_to(tx)?;
    let before = page.list().effective();
    let page_ids = relabel(tx, page, to).await?;
    if !page_ids.is_empty() {
        tx.signal(WorkspaceSignal::Pages(PageSet::Changed {
            before,
            after: page.list().effective(),
            page_ids,
        }));
    }
    Ok(())
}

/// Puts somebody on the list of a page, which gets one of its own for that.
async fn share(
    tx: &mut WorkspaceTx,
    page: &mut LivePage,
    to: Grantee,
    level: AccessLevel,
) -> Result<(), DbError> {
    page.belongs_to(tx)?;
    match page.list() {
        PageList::Inherited(_) => change_mode(tx, page, SharingMode::Extended).await?,
        PageList::Extended { .. } | PageList::Restricted(_) => {}
    }
    grant(tx, page.list().effective(), to, level).await
}

/// Makes sure that `person` can do at least `level` with the page and what goes with it. Somebody who can
/// already, in whatever way, is not put on its list, and never loses anything.
pub(crate) async fn share_at_least(
    tx: &mut WorkspaceTx,
    page: &mut LivePage,
    person: UserId,
    level: AccessLevel,
) -> Result<(), DbError> {
    page.belongs_to(tx)?;
    let who = Grantee::User { user_id: person };
    if level_on(tx, page.list().effective(), who).await? >= Some(level) {
        return Ok(());
    }
    share(tx, page, who, level).await?;
    tx.access_changed(Readers::People(vec![person]));
    Ok(())
}

/// Takes somebody off the page's own list. One that only added people and has none left is dropped.
async fn unshare(tx: &mut WorkspaceTx, page: &mut LivePage, from: Grantee) -> Result<(), DbError> {
    page.belongs_to(tx)?;
    match page.list() {
        PageList::Inherited(_) => Ok(()),
        PageList::Restricted(own) => ungrant(tx, own, from).await,
        PageList::Extended { own, .. } => {
            ungrant(tx, own, from).await?;
            if grantees_on(tx, own).await?.is_empty() {
                change_mode(tx, page, SharingMode::Inherited).await
            } else {
                Ok(())
            }
        }
    }
}

/// Refuses a change after which somebody would keep more than was asked for, from what is above the page: it would
/// look as if they had less. So nobody is told that somebody has no access who still has all of it. Whoever has a line
/// on the page's own list can be taken off it all the same, and the answer says what they have then.
async fn check_above(tx: &mut WorkspaceTx, page: &LivePage, wish: SetGrant) -> Result<(), DbError> {
    page.belongs_to(tx)?;
    let above = match page.list() {
        PageList::Restricted(_) => return Ok(()),
        PageList::Inherited(above) => above,
        PageList::Extended { own, parent } => {
            if wish.change == GrantChange::Remove
                && grantees_on(tx, own).await?.contains(&wish.grantee)
            {
                return Ok(());
            }
            parent
        }
    };
    let asked = match wish.change {
        GrantChange::Set { level } => Some(level),
        GrantChange::Remove => None,
    };
    if level_on(tx, above, wish.grantee).await? > asked {
        return Err(WIDER_ABOVE.into());
    }
    Ok(())
}

/// What somebody may do where `list` decides, whatever a page below adds: a person in every way there is,
/// a group by itself or as a part of everyone.
///
/// Everyone does not include guests. So a group in which there are only guests has nothing from a grant
/// to everyone, and can be given less than that. Of a group with others in it, this is what those have: its guests have
/// `edit` at most, and nothing from a grant to everyone.
async fn level_on(
    tx: &mut WorkspaceTx,
    list: AccessListId,
    who: Grantee,
) -> Result<Option<AccessLevel>, DbError> {
    let workspace = tx.scope().workspace_id();
    let level: Option<i16> = match who {
        Grantee::User { user_id } => {
            let sql = concat!(
                readable_cte!(among "SELECT $5::uuid"),
                "SELECT level FROM readable WHERE id = $5"
            );
            let found: Option<(i16,)> = as_person(sql, workspace, user_id, AccessLevel::Full)
                .bind(list.0)
                .fetch_optional(tx.conn())
                .await?;
            found.map(|(level,)| level)
        }
        Grantee::Everyone | Grantee::Group { .. } => {
            let (_, group) = columns(who);
            sqlx::query_scalar(concat!(
                "WITH RECURSIVE ",
                chain_cte!("$2"),
                " SELECT max(g.level) FROM chain c
                    JOIN access_grants g ON g.workspace_id = $1 AND g.access_list_id = c.id
                   WHERE g.user_id IS NULL AND (g.group_id = $3 OR g.group_id IS NULL AND (
                     $3::uuid IS NULL OR EXISTS (
                       SELECT 1 FROM group_members gm
                         JOIN memberships m ON m.workspace_id = $1 AND m.user_id = gm.user_id
                        WHERE gm.workspace_id = $1 AND gm.group_id = $3 AND m.role <> 'guest')))"
            ))
            .bind(workspace.0)
            .bind(list.0)
            .bind(group)
            .fetch_one(tx.conn())
            .await?
        }
    };
    level.map(decode).transpose()
}

impl Db {
    /// Shares a page with somebody, changes their level, or stops sharing it with them. It counts for the
    /// pages below that do not stand alone. The answer says what they can do with this page then, in whatever way, and who
    /// can do more or less.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_PAGE`], [`Refusal::LEVEL_TOO_LOW`] below full access, [`Refusal::PAGE_TRASHED`].
    /// `not_found` for somebody who is not in the workspace, `bad_request` for a name that several people have,
    /// `conflict` for full access for a guest,
    /// `inherited_access_is_wider` if they would keep more than this from what is above, also for whoever is to have none
    /// and is not on the page's own list, and
    /// `last_full_access` if nobody would have full access. Otherwise fails if a query fails.
    pub async fn set_page_grant(
        &self,
        scope: &Scope,
        page: PageId,
        wish: impl Into<GrantWish>,
    ) -> Result<LevelSet, DbError> {
        let wish = wish.into();
        retry(|| self.set_page_grant_once(scope, page, &wish)).await
    }

    async fn set_page_grant_once(
        &self,
        scope: &Scope,
        page: PageId,
        wish: &GrantWish,
    ) -> Result<LevelSet, DbError> {
        let mut tx = self.write_in(scope).await?;
        let mut page = tx.live_page(page, AccessLevel::Full).await?;
        let wish = granted(&mut tx, wish).await?;
        let before = WhoReads::on(&mut tx, page.list().effective()).await?;
        check_above(&mut tx, &page, wish).await?;
        match wish.change {
            GrantChange::Set { level } => share(&mut tx, &mut page, wish.grantee, level).await?,
            GrantChange::Remove => unshare(&mut tx, &mut page, wish.grantee).await?,
        }
        let list = page.list().effective();
        commit_grant(tx, list, (before, wish.grantee)).await
    }
}

/// The last step of a change to who can open something. `list` is the one that decides there now, and `before` who could
/// open it when the change began. It touches `readers`.
pub(super) async fn commit_access(
    mut tx: WorkspaceTx,
    list: AccessListId,
    (before, readers): (WhoReads, Readers),
) -> Result<AccessChanged, DbError> {
    let readers = settle(&mut tx, list, (before, readers)).await?;
    tx.commit().await?;
    Ok(AccessChanged { readers })
}

/// The same for a change to the line of one person, one group or everyone, whom `about` names. A line is not all that
/// gives them access, so the answer says what they can do now, of a group as [`level_on`] says it.
pub(super) async fn commit_grant(
    mut tx: WorkspaceTx,
    list: AccessListId,
    (before, about): (WhoReads, Grantee),
) -> Result<LevelSet, DbError> {
    let readers = readers_of(&mut tx, about).await?;
    let now = match settle(&mut tx, list, (before, readers)).await? {
        Some(readers) => Some(LevelNow {
            level: level_on(&mut tx, list, about).await?.into(),
            readers,
        }),
        None => None,
    };
    tx.commit().await?;
    Ok(LevelSet { now })
}

/// Refuses if nobody has full access any more. Otherwise ends the invites that rested on access that is gone, and
/// announces whom the change touches (`readers`). What is answered is read here, before the commit: nobody can look
/// afterwards who has taken away their own access. For them there is nothing.
async fn settle(
    tx: &mut WorkspaceTx,
    list: AccessListId,
    (before, readers): (WhoReads, Readers),
) -> Result<Option<LevelsChange>, DbError> {
    require_held(tx, list).await?;
    prune_page_invites(tx).await?;
    tx.access_changed(readers);
    let now = WhoReads::on(tx, list).await?;
    before.changed_to(&now, tx).await
}
