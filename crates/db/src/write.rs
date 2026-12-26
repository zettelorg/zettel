//! Transactions: who may write, in what order, and what is announced afterwards.
//!
//! Every function that writes inside a workspace takes a [`Scope`], opens [`Db::write_in`], decides
//! what is allowed from what it reads there, and commits. The lock on the workspace's row makes
//! those writers wait for each other, so nothing a decision rests on can change under it.

use std::time::Duration;

use sqlx::{PgConnection, Postgres, Transaction};
use zettel_api::{WorkspaceId, WorkspaceRole};

use crate::scope::role_in;
use crate::{
    AccountSignal, Committed, Db, DbError, Refusal, Scope, WorkspaceAudit, WorkspaceSignal,
};

/// How long a `COMMIT` may take before its outcome counts as unknown. Tests do not wait that long.
const COMMIT_LIMIT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 10 });
/// How often to ask whether a lost commit is over.
const ASK_AGAIN: Duration = Duration::from_secs(1);
/// How long a lost commit without a workspace gets to finish: there is no lock to ask for.
const SETTLE: Duration = Duration::from_secs(5);

/// An open transaction. Dropping it undoes it.
#[derive(Debug)]
struct Open {
    tx: Transaction<'static, Postgres>,
    db: Db,
}

impl Open {
    /// Commits, then announces. Both happen in a task of their own, so a client that disconnects
    /// now cannot separate them: a revocation that is stored is also announced.
    async fn commit(self, committed: Committed) -> Result<(), DbError> {
        let commits = self.db.commits.clone();
        commits
            .spawn(self.commit_and_announce(committed))
            .await
            .unwrap_or_else(|panicked| Err(DbError::Internal(panicked.into())))
    }

    async fn commit_and_announce(self, committed: Committed) -> Result<(), DbError> {
        let Self { tx, db } = self;
        let locked = match &committed {
            Committed::Workspace { id, .. } => Some(*id),
            Committed::Account(_) | Committed::Resync => None,
        };
        let turn = db.hub.turn(&committed).await;
        let mut commit = Box::pin(tx.commit());
        let Ok(answer) = tokio::time::timeout(COMMIT_LIMIT, &mut commit).await else {
            db.hub.announce(Committed::Resync);
            drop(turn);
            db.commits.clone().spawn(async move {
                match commit.await {
                    Ok(()) => db.hub.announce(Committed::Resync),
                    Err(_lost) => settle(db, locked).await,
                }
            });
            return Err(DbError::Unavailable(anyhow::anyhow!(
                "COMMIT did not answer within {COMMIT_LIMIT:?}"
            )));
        };
        let answer = answer.map_err(DbError::from);
        match &answer {
            Ok(()) => db.hub.announce(committed),
            // The connection broke, and Postgres may or may not have committed before it did.
            Err(error @ DbError::Unavailable(_)) if !error.is_retryable() => {
                db.hub.announce(Committed::Resync);
                db.commits.clone().spawn(settle(db.clone(), locked));
            }
            // Postgres refused, so nothing was stored.
            Err(_) => {}
        }
        drop(turn);
        answer
    }
}

/// A write to accounts and sessions, outside any workspace.
#[derive(Debug)]
pub(crate) struct WriteTx {
    open: Open,
    signals: Vec<AccountSignal>,
}

impl WriteTx {
    pub(crate) fn conn(&mut self) -> &mut PgConnection {
        &mut self.open.tx
    }

    /// Announces `signal` if, and only if, the transaction is committed.
    pub(crate) fn signal(&mut self, signal: AccountSignal) {
        self.signals.push(signal);
    }

    pub(crate) async fn commit(self) -> Result<(), DbError> {
        self.open.commit(Committed::Account(self.signals)).await
    }
}

/// Waits until a commit whose answer was lost is over, one way or the other, then tells everyone to
/// load everything again. The first `Resync` may have come before the commit landed, and whoever
/// loaded the old state then would never learn of a revocation.
async fn settle(db: Db, workspace_id: Option<WorkspaceId>) {
    let Some(workspace_id) = workspace_id else {
        tokio::time::sleep(SETTLE).await;
        db.hub.announce(Committed::Resync);
        return;
    };
    // The commit holds the workspace's lock until it is over.
    while let Err(DbError::Unavailable(_)) = db.write_as_invitee(workspace_id).await {
        if db.pool.is_closed() {
            return;
        }
        tokio::time::sleep(ASK_AGAIN).await;
    }
    db.hub.announce(Committed::Resync);
}

/// A write that holds the lock of a workspace, by someone who need not be a member.
#[derive(Debug)]
pub(crate) struct LockedTx {
    open: Open,
    workspace: WorkspaceId,
    signals: Vec<WorkspaceSignal>,
}

impl LockedTx {
    pub(crate) fn conn(&mut self) -> &mut PgConnection {
        &mut self.open.tx
    }

    /// Announces `signal` if, and only if, the transaction is committed.
    pub(crate) fn signal(&mut self, signal: WorkspaceSignal) {
        self.signals.push(signal);
    }

    pub(crate) async fn commit(self) -> Result<(), DbError> {
        let committed = Committed::Workspace {
            id: self.workspace,
            signals: self.signals,
        };
        self.open.commit(committed).await
    }
}

/// A write by a member of the workspace, whose role was read after its lock was taken.
#[derive(Debug)]
pub(crate) struct WorkspaceTx {
    locked: LockedTx,
    scope: Scope,
}

impl WorkspaceTx {
    pub(crate) fn conn(&mut self) -> &mut PgConnection {
        self.locked.conn()
    }

    /// Announces `signal` if, and only if, the transaction is committed.
    pub(crate) fn signal(&mut self, signal: WorkspaceSignal) {
        self.locked.signal(signal);
    }

    pub(crate) async fn commit(self) -> Result<(), DbError> {
        self.locked.commit().await
    }

    /// Who writes, with the role they have now.
    pub(crate) fn scope(&self) -> &Scope {
        &self.scope
    }

    /// `forbidden`, unless the caller still has `role` or more, and their credential goes that far:
    /// managing the workspace takes a token with the `admin` scope, and what only owners do takes a
    /// person at a browser.
    pub(crate) fn require(&self, role: WorkspaceRole) -> Result<(), DbError> {
        self.scope.require(role).map_err(DbError::from)
    }

    /// Writes a line to the workspace's audit log, as part of this transaction.
    pub(crate) async fn audit(&mut self, entry: &WorkspaceAudit<'_>) -> Result<(), DbError> {
        entry.record(self.locked.conn(), &self.scope).await
    }
}

impl Db {
    async fn open(&self) -> Result<Open, DbError> {
        Ok(Open {
            tx: self.pool.begin().await?,
            db: self.clone(),
        })
    }

    /// A transaction outside any workspace.
    pub(crate) async fn write(&self) -> Result<WriteTx, DbError> {
        Ok(WriteTx {
            open: self.open().await?,
            signals: Vec::new(),
        })
    }

    /// A transaction that holds the workspace's lock, for someone who is no member yet.
    pub(crate) async fn write_as_invitee(
        &self,
        workspace: WorkspaceId,
    ) -> Result<LockedTx, DbError> {
        let mut open = self.open().await?;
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
        })
    }

    /// A transaction for a member. Someone who has left since `scope` was made is refused like a
    /// stranger, and an API token that can only read is refused at once.
    pub(crate) async fn write_in(&self, scope: &Scope) -> Result<WorkspaceTx, DbError> {
        scope.may_write()?;
        let mut locked = self.write_as_invitee(scope.workspace_id()).await?;
        let role = role_in(locked.conn(), scope.workspace_id(), scope.user_id()).await?;
        Ok(WorkspaceTx {
            locked,
            scope: scope.clone().with_role(role),
        })
    }
}

/// Runs `attempt`, a whole transaction, again when Postgres undid it to resolve a deadlock.
pub(crate) async fn retry<T, F, Fut>(mut attempt: F) -> Result<T, DbError>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, DbError>>,
{
    for _ in 0..2 {
        match attempt().await {
            Err(error) if error.is_retryable() => {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            outcome => return outcome,
        }
    }
    attempt().await
}

#[cfg(test)]
#[path = "write_tests.rs"]
mod tests;
