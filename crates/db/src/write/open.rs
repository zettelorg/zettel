//! The ways to begin a transaction.

use tokio::time::Instant;
use zettel_api::WorkspaceId;

use super::attempts::began;
use super::{LockedTx, Open, Row, TxId, WorkspaceTx, WriteTx};
use crate::approval::Told;
use crate::once::{By, Naming};
use crate::queue::Turn;
use crate::{Db, DbError, Refusal, Scope};

impl Db {
    /// The only way to a transaction, so no change that has a name is made without storing it: see `once`.
    /// It is the first thing that is stored, while this holds nothing that others wait for.
    async fn open(&self, by: By, turn: Option<Turn>, began: Instant) -> Result<Open, DbError> {
        let mut tx = self.pool.begin().await?;
        let naming = Naming::begin(&mut tx, by).await?;
        Ok(Open {
            tx,
            db: self.clone(),
            turn,
            row: Row::Shared,
            naming,
            made: None,
            began,
        })
    }

    /// A transaction outside any workspace, in the name of `by`.
    pub(crate) async fn write(&self, by: impl Into<By>) -> Result<WriteTx, DbError> {
        Ok(WriteTx {
            open: self.open(by.into(), None, began()).await?,
            signals: Vec::new(),
        })
    }

    /// A transaction that holds the workspace's lock, for someone who is no member yet.
    pub(crate) async fn write_as_invitee(
        &self,
        workspace: WorkspaceId,
        by: impl Into<By>,
    ) -> Result<LockedTx, DbError> {
        let began = began();
        // Before a connection is taken: see `queue.rs`.
        let turn = self.queue.turn(workspace).await?;
        let mut open = self.open(by.into(), Some(turn), began).await?;
        // A statement of its own: everything else is read by later ones, and so sees what was
        // committed while this one waited. One statement that locks and reads sees old rows.
        let found: Option<i32> =
            sqlx::query_scalar("SELECT 1 FROM workspaces WHERE id = $1 FOR NO KEY UPDATE")
                .bind(workspace.0)
                .fetch_optional(&mut *open.tx)
                .await?;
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
