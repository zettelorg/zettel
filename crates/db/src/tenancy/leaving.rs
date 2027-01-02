//! An account leaves every workspace that it is in, without anybody asking there: one that was given up (`sso/given_up.rs`)
//! or deleted (`identity/deleting.rs`). Each workspace is a step of its own, and its membership is what is still to be done,
//! so a server that stops in between goes on with it.
//!
//! What a deleted account leaves behind:
//!
//! | What | What becomes of it |
//! | --- | --- |
//! | pages in team spaces | nothing |
//! | pages in its private space | in the trash, where an admin can take the space over, and gone after 30 days |
//! | pages there that it shared with somebody, and those above them | they stay where they are, and an admin can take them over |
//! | its imports | those under way end, and what was kept of their exports goes. The pages that they made stay |
//! | a workspace that had nobody else in it | goes 30 days after the last of its people. Until then it has its one member, who cannot sign in |
//! | a workspace that has others and no other owner | the account stays in it until there is one |

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{UserId, WorkspaceId, WorkspaceRole};

use super::workspaces::mark_deleted;
use super::{finish_people, has_other_owners, take_out};
use crate::access::give_up_private_space;
use crate::identity::locks::lock_enabled;
use crate::imports::give_up_imports;
use crate::once::Unnamed;
use crate::steps::{in_time, statement};
use crate::write::{LockedTx, retry};
use crate::{Db, DbError, Readers, Refusal, WorkspaceAudit, WorkspaceSignal};

/// Why an account leaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Leaving {
    /// Nobody has ever used it.
    GivenUp,
    Deleted,
}

/// Whether the account of the member `u` was deleted after the workspace `w` was marked: it has 30 days of its own, and the
/// mark is not its one yet.
macro_rules! left_later {
    () => {
        "(u.deleted_at > w.goes_at - interval '30 days') IS TRUE"
    };
}

/// Whether the workspace, which is locked, is due, and nobody has left it since it was marked. Its date may have been moved
/// since somebody looked, and whoever has just left may still be without one.
async fn is_due(conn: &mut PgConnection, workspace: WorkspaceId) -> Result<bool, DbError> {
    Ok(sqlx::query_scalar(concat!(
        "SELECT (w.goes_at <= now()) IS TRUE AND NOT EXISTS (
           SELECT 1 FROM memberships m JOIN users u ON u.id = m.user_id
            WHERE m.workspace_id = w.id AND ",
        left_later!(),
        ") FROM workspaces w WHERE w.id = $1"
    ))
    .bind(workspace.0)
    .fetch_one(conn)
    .await?)
}

/// Whether everybody in the workspace has deleted their account. `None` if nobody is in it.
async fn is_left(conn: &mut PgConnection, workspace: WorkspaceId) -> Result<Option<bool>, DbError> {
    Ok(sqlx::query_scalar(
        "SELECT bool_and(u.deleted_at IS NOT NULL) FROM memberships m JOIN users u ON u.id = m.user_id
          WHERE m.workspace_id = $1",
    )
    .bind(workspace.0)
    .fetch_one(conn)
    .await?)
}

async fn has_others(
    tx: &mut LockedTx,
    workspace: WorkspaceId,
    user: UserId,
) -> Result<bool, DbError> {
    let sql = concat!("SELECT ", has_other_owners!("$1", "$2"));
    Ok(sqlx::query_scalar(sql)
        .bind(workspace.0)
        .bind(user.0)
        .fetch_one(tx.conn())
        .await?)
}

impl Db {
    /// Lets `user` leave the workspace, unless they are its only owner.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub(crate) async fn leave(
        &self,
        workspace: WorkspaceId,
        user: UserId,
        why: Leaving,
    ) -> Result<(), DbError> {
        in_time(retry(|| self.leave_once(workspace, user, why))).await
    }

    async fn leave_once(
        &self,
        workspace: WorkspaceId,
        user: UserId,
        why: Leaving,
    ) -> Result<(), DbError> {
        let tx = self.write_as_invitee(workspace, Unnamed::Machine).await;
        let mut tx = match tx {
            Err(DbError::Refused(Refusal::NO_WORKSPACE)) => return Ok(()),
            tx => tx?,
        };
        if lock_enabled(tx.conn(), user).await? {
            // An admin has given it to somebody meanwhile.
            return Ok(());
        }
        let Some(role) = tx.role_of(user).await? else {
            return Ok(());
        };
        if why == Leaving::Deleted && is_left(tx.conn(), workspace).await? == Some(true) {
            sqlx::query("UPDATE workspaces SET goes_at = now() + interval '30 days' WHERE id = $1")
                .bind(workspace.0)
                .execute(tx.conn())
                .await?;
            return tx.commit().await;
        }
        if role == WorkspaceRole::Owner && !has_others(&mut tx, workspace, user).await? {
            return Ok(());
        }
        let mut tx = tx.go_on_as(user).await?;
        let entry = match why {
            Leaving::GivenUp => WorkspaceAudit::MemberGivenUp { user },
            Leaving::Deleted => {
                give_up_private_space(&mut tx, user).await?;
                give_up_imports(&mut tx, user).await?;
                WorkspaceAudit::MemberDeleted { user }
            }
        };
        take_out(&mut tx, user).await?;
        tx.audit(&entry).await?;
        finish_people(&mut tx, Some(Readers::People(vec![user]))).await?;
        tx.commit().await?;
        self.imports_due.notify_one();
        Ok(())
    }

    /// Lets every deleted account leave the workspaces that it is still in. Run it again and again, as
    /// [`Db::empty_given_up`].
    pub(crate) async fn leave_with_deleted_accounts(&self) -> Result<(), DbError> {
        let places = sqlx::query_as(concat!(
            "SELECT m.workspace_id, m.user_id FROM users u JOIN memberships m ON m.user_id = u.id
               JOIN workspaces w ON w.id = m.workspace_id
              WHERE u.deleted_at IS NOT NULL AND w.deleted_at IS NULL AND (w.goes_at IS NULL OR ",
            left_later!(),
            ") ORDER BY m.user_id, m.workspace_id"
        ));
        let places: Vec<(Uuid, Uuid)> = statement(places.fetch_all(&self.pool)).await?;
        let mut done = Ok(());
        for (workspace, user) in places {
            let (workspace, user) = (WorkspaceId(workspace), UserId(user));
            // One that fails does not hold up the others.
            if let Err(error) = self.leave(workspace, user, Leaving::Deleted).await {
                done = Err(error);
            }
        }
        done
    }

    /// Deletes the workspaces that were left 30 days ago, and that nobody has come into since.
    pub(crate) async fn end_left_workspaces(&self) -> Result<u64, DbError> {
        let due = sqlx::query_scalar(
            "SELECT id FROM workspaces WHERE goes_at <= now() AND deleted_at IS NULL ORDER BY goes_at",
        );
        let due: Vec<Uuid> = statement(due.fetch_all(&self.pool)).await?;
        let mut ended = 0;
        let mut done = Ok(());
        for workspace in due.into_iter().map(WorkspaceId) {
            // One that fails does not hold up the others.
            match in_time(retry(|| self.end_left_once(workspace))).await {
                Ok(count) => ended += count,
                Err(error) => done = Err(error),
            }
        }
        done.map(|()| ended)
    }

    async fn end_left_once(&self, workspace: WorkspaceId) -> Result<u64, DbError> {
        let mut tx = match self.write_as_invitee(workspace, Unnamed::Machine).await {
            Err(DbError::Refused(Refusal::NO_WORKSPACE)) => return Ok(0),
            tx => tx?,
        };
        if is_left(tx.conn(), workspace).await? == Some(true) {
            if !is_due(tx.conn(), workspace).await? {
                // `leave_with_deleted_accounts` gives it another date, or has done so.
                return Ok(0);
            }
            let last = "SELECT user_id FROM memberships WHERE workspace_id = $1 ORDER BY role <> 'owner', user_id LIMIT 1";
            let last: Uuid = sqlx::query_scalar(last)
                .bind(workspace.0)
                .fetch_one(tx.conn())
                .await?;
            mark_deleted(tx.conn(), workspace, UserId(last)).await?;
            tx.signal(WorkspaceSignal::WorkspaceDeleted);
            tx.commit().await?;
            return Ok(1);
        }
        // A rule of the sign-in provider has let somebody in.
        sqlx::query("UPDATE workspaces SET goes_at = NULL WHERE id = $1")
            .bind(workspace.0)
            .execute(tx.conn())
            .await?;
        tx.commit().await?;
        Ok(0)
    }
}
