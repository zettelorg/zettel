//! The ways to begin a transaction.

use zettel_api::WorkspaceId;

use super::attempts::began;
use super::commit::Open;
use super::places::Lane;
use super::{LockedTx, TxId, WorkspaceTx, WriteTx};
use crate::approval::Told;
use crate::identity::disabling::lock_admins;
use crate::once::By;
use crate::{Db, DbError, InstanceAdmin, Refusal, Scope};

/// What is locked before the workspace: see the order in `write.rs`.
enum First {
    Nothing,
    /// `instance_settings`.
    Settings,
}

impl Db {
    /// A transaction outside any workspace, in the name of `by`.
    pub(crate) async fn write(&self, by: impl Into<By>) -> Result<WriteTx, DbError> {
        let by = by.into();
        let entrance = self.places.enter(Lane::Requests, by.change())?;
        Ok(WriteTx {
            open: Open::begin((self, entrance), by, None, began()).await?,
            signals: Vec::new(),
        })
    }

    /// A transaction that holds the workspace's lock, for someone who is no member yet.
    pub(crate) fn write_as_invitee(
        &self,
        workspace: WorkspaceId,
        by: impl Into<By>,
    ) -> impl Future<Output = Result<LockedTx, DbError>> {
        // On the heap: every task that writes has this in it.
        Box::pin(self.lock_workspace(workspace, by.into(), First::Nothing))
    }

    /// The same for an admin of the server who changes what counts for all of it and does something in this workspace
    /// with that. Whoever changes who is an admin waits, and who that is was not looked at yet.
    pub(crate) fn write_for_the_server(
        &self,
        workspace: WorkspaceId,
        admin: &InstanceAdmin,
    ) -> impl Future<Output = Result<LockedTx, DbError>> {
        Box::pin(self.lock_workspace(workspace, admin.into(), First::Settings))
    }

    async fn lock_workspace(
        &self,
        workspace: WorkspaceId,
        by: By,
        first: First,
    ) -> Result<LockedTx, DbError> {
        let began = began();
        // Before the wait for the others: the same request may come again meanwhile.
        let entrance = self.places.enter(Lane::Requests, by.change())?;
        // Before a connection is taken: see `queue.rs`.
        let turn = self.queue.turn(workspace).await;
        let turn = turn.map_err(|error| entrance.explain(error))?;
        let mut open = Open::begin((self, entrance), by, Some(turn), began).await?;
        match first {
            First::Nothing => {}
            First::Settings => lock_admins(open.conn()).await?,
        }
        // A statement of its own: everything else is read by later ones, and so sees what was
        // committed while this one waited. One statement that locks and reads sees old rows.
        let found: Option<i32> = sqlx::query_scalar(
            "SELECT 1 FROM workspaces WHERE id = $1 AND deleted_at IS NULL FOR NO KEY UPDATE",
        )
        .bind(workspace.0)
        .fetch_optional(open.conn())
        .await
        .map_err(|error| open.place.explain(error.into()))?;
        found.ok_or(Refusal::NO_WORKSPACE)?;
        Ok(LockedTx {
            open,
            workspace,
            signals: Vec::new(),
            general: None,
        })
    }

    /// A transaction for a member. Someone who has left since `scope` was made is refused like a
    /// stranger, someone whose session or token has ended like someone who is not signed in, and an
    /// API token that can only read is refused at once.
    pub(crate) async fn write_in(&self, scope: &Scope) -> Result<WorkspaceTx, DbError> {
        scope.may_write()?;
        let mut locked = self.write_as_invitee(scope.workspace_id(), scope).await?;
        let scope = scope.hold(locked.conn()).await?;
        Ok(WorkspaceTx {
            id: TxId::next(),
            locked,
            scope,
            told: Told::default(),
        })
    }
}
