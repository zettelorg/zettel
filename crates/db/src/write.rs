//! Transactions: who may write, in what order, and what is announced afterwards.
//!
//! Every function that writes inside a workspace takes a [`Scope`], opens [`Db::write_in`], decides
//! what is allowed from what it reads there, and commits. The lock on the workspace's row makes
//! those writers wait for each other, so nothing a decision rests on can change under it.

use std::time::Duration;

use sqlx::{PgConnection, Postgres, Transaction};
use uuid::Uuid;
use zettel_api::{ApiErrorCode, AuditAction, WorkspaceId, WorkspaceRole};

use crate::scope::role_in;
use crate::{Committed, Db, DbError, Refusal, Scope, Signal, audit};

/// How long a `COMMIT` may take before its outcome counts as unknown. Tests do not wait that long.
const COMMIT_LIMIT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 10 });
/// How often to ask whether a lost commit is over.
const ASK_AGAIN: Duration = Duration::from_secs(1);
/// How long a lost commit without a workspace gets to finish: there is no lock to ask for.
const SETTLE: Duration = Duration::from_secs(5);

/// A transaction, and what to announce once it is committed. Dropping it undoes it.
#[derive(Debug)]
pub(crate) struct WriteTx {
    tx: Transaction<'static, Postgres>,
    db: Db,
    workspace_id: Option<WorkspaceId>,
    signals: Vec<Signal>,
}

impl WriteTx {
    pub(crate) fn conn(&mut self) -> &mut PgConnection {
        &mut self.tx
    }

    /// Announces `signal` if, and only if, the transaction is committed.
    pub(crate) fn signal(&mut self, signal: Signal) {
        self.signals.push(signal);
    }

    /// Commits, then announces. Both happen in a task of their own, so a client that disconnects
    /// now cannot separate them: a revocation that is stored is also announced.
    pub(crate) async fn commit(self) -> Result<(), DbError> {
        let commits = self.db.commits.clone();
        commits
            .spawn(self.commit_and_announce())
            .await
            .unwrap_or_else(|panicked| Err(DbError::Internal(panicked.into())))
    }

    async fn commit_and_announce(self) -> Result<(), DbError> {
        let Self {
            tx,
            db,
            workspace_id,
            signals,
        } = self;
        let turn = db.hub.turn(workspace_id).await;
        let mut commit = Box::pin(tx.commit());
        let Ok(answer) = tokio::time::timeout(COMMIT_LIMIT, &mut commit).await else {
            db.hub.resync();
            drop(turn);
            db.commits.clone().spawn(async move {
                match commit.await {
                    Ok(()) => db.hub.resync(),
                    Err(_lost) => settle(db, workspace_id).await,
                }
            });
            return Err(DbError::Unavailable(anyhow::anyhow!(
                "COMMIT did not answer within {COMMIT_LIMIT:?}"
            )));
        };
        let answer = answer.map_err(DbError::from);
        match &answer {
            Ok(()) => db.hub.announce(Committed {
                workspace_id,
                signals,
            }),
            // The connection broke, and Postgres may or may not have committed before it did.
            Err(error @ DbError::Unavailable(_)) if !error.is_retryable() => {
                db.hub.resync();
                db.commits.clone().spawn(settle(db.clone(), workspace_id));
            }
            // Postgres refused, so nothing was stored.
            Err(_) => {}
        }
        drop(turn);
        answer
    }
}

/// Waits until a commit whose answer was lost is over, one way or the other, then tells everyone to
/// load everything again. The first `Resync` may have come before the commit landed, and whoever
/// loaded the old state then would never learn of a revocation.
async fn settle(db: Db, workspace_id: Option<WorkspaceId>) {
    let Some(workspace_id) = workspace_id else {
        tokio::time::sleep(SETTLE).await;
        db.hub.resync();
        return;
    };
    // The commit holds the workspace's lock until it is over.
    while let Err(DbError::Unavailable(_)) = db.write_as_invitee(workspace_id).await {
        if db.pool.is_closed() {
            return;
        }
        tokio::time::sleep(ASK_AGAIN).await;
    }
    db.hub.resync();
}

/// A write inside one workspace. It holds the workspace's lock, and `role` was read after taking
/// it.
#[derive(Debug)]
pub(crate) struct WorkspaceTx {
    tx: WriteTx,
    scope: Scope,
}

impl WorkspaceTx {
    pub(crate) fn conn(&mut self) -> &mut PgConnection {
        self.tx.conn()
    }

    pub(crate) fn signal(&mut self, signal: Signal) {
        self.tx.signal(signal);
    }

    pub(crate) async fn commit(self) -> Result<(), DbError> {
        self.tx.commit().await
    }

    /// Who writes, with the role they have now.
    pub(crate) fn scope(&self) -> &Scope {
        &self.scope
    }

    /// `forbidden`, unless the caller still has `role` or more.
    pub(crate) fn require(&self, role: WorkspaceRole) -> Result<(), DbError> {
        if self.scope.role() >= role {
            Ok(())
        } else {
            Err(NOT_ALLOWED.into())
        }
    }

    /// Writes a line to the workspace's audit log, as part of this transaction.
    pub(crate) async fn audit(
        &mut self,
        action: AuditAction,
        subject: Option<Uuid>,
        detail: Option<&str>,
    ) -> Result<(), DbError> {
        audit::record(self.tx.conn(), &self.scope, action, subject, detail).await
    }
}

const NOT_ALLOWED: Refusal = Refusal::new(
    ApiErrorCode::Forbidden,
    "your role in this workspace does not allow this",
);

impl Db {
    /// A transaction outside any workspace: accounts and sessions.
    pub(crate) async fn write(&self) -> Result<WriteTx, DbError> {
        Ok(WriteTx {
            tx: self.pool.begin().await?,
            db: self.clone(),
            workspace_id: None,
            signals: Vec::new(),
        })
    }

    /// A transaction that holds the workspace's lock, for someone who is no member yet.
    pub(crate) async fn write_as_invitee(
        &self,
        workspace: WorkspaceId,
    ) -> Result<WriteTx, DbError> {
        let mut tx = self.write().await?;
        tx.workspace_id = Some(workspace);
        // A statement of its own: everything else is read by later ones, and so sees what was
        // committed while this one waited. One statement that locks and reads sees old rows.
        let found: Option<i32> =
            sqlx::query_scalar("SELECT 1 FROM workspaces WHERE id = $1 FOR NO KEY UPDATE")
                .bind(workspace.0)
                .fetch_optional(tx.conn())
                .await?;
        found.ok_or(Refusal::NO_WORKSPACE)?;
        Ok(tx)
    }

    /// A transaction for a member. Someone who has left since `scope` was made is refused like a
    /// stranger.
    pub(crate) async fn write_in(&self, scope: &Scope) -> Result<WorkspaceTx, DbError> {
        let mut tx = self.write_as_invitee(scope.workspace_id()).await?;
        let role = role_in(tx.conn(), scope.workspace_id(), scope.user_id()).await?;
        Ok(WorkspaceTx {
            tx,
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
