//! Transactions: who may write, in what order, and what is announced afterwards.
//!
//! Every function that writes inside a workspace takes a [`Scope`], opens [`Db::write_in`], decides
//! what is allowed from what it reads there, and commits. Those writers wait for each other, first in
//! this process and then by the lock on the workspace's row, so nothing a decision rests on can
//! change under it. Nor can what the request was sent with: see [`Scope::hold`].
//!
//! Every transaction takes its locks in this order, and skips those it does not need:
//!
//! 1. `instance_settings`, for whoever claims the server or changes who is an admin,
//! 2. the workspace,
//! 3. `users`,
//! 4. sessions, and then API tokens. A password reset deletes them in this order, each in a
//!    statement of its own, so that it sees a token that a session made while the reset waited,
//! 5. `sso_attempts`, `sso_pending_links` and `identities`. All of them belong to an account, and
//!    whoever changes one that others can see holds that account's lock,
//! 6. everything else. Spaces, access lists and pages are changed by nobody who does not hold the
//!    workspace's lock, so there is no order to keep among them: one statement may lock lists and pages
//!    together, as `tree::relabel` does. A write without that lock, such as a visit, therefore changes
//!    none of the three.
//!
//! One transaction breaks the order on purpose. A password reset takes no lock of a workspace (see
//! `end_all_invites_of`), but the line it writes to a workspace's log refers to the workspace's row,
//! and so asks for that row after the reset has deleted invites. Deleting the workspace holds the row
//! and wants the invites. Postgres then undoes one of the two, and [`retry`] runs it again: both
//! `reset_password` and `delete_workspace` need it.
//!
//! What is on pages is written by [`ApartTx`], which takes no lock of the workspace.

mod apart;
mod commit;

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sqlx::PgConnection;
use tokio::time::Instant;
use zettel_api::{
    AccessListId, AuditEntryId, UserId, WorkspaceId, WorkspaceName, WorkspaceRole, WorkspaceSlug,
};

use crate::access::{open_general, welcome};
use crate::codec::decode;
use crate::{
    AccountSignal, Actor, Committed, Db, DbError, InstanceAudit, Readers, Refusal, Scope,
    WorkspaceAudit, WorkspaceSignal,
};
pub(crate) use apart::ApartTx;
pub use commit::WRITE_LIMIT;
pub(crate) use commit::is_open;
use commit::{Open, Row};

/// A write to accounts and sessions, outside any workspace.
#[derive(Debug)]
pub(crate) struct WriteTx {
    open: Open,
    signals: Vec<AccountSignal>,
}

impl WriteTx {
    pub(crate) fn conn(&mut self) -> &mut PgConnection {
        self.open.conn()
    }

    /// Announces `signal` if, and only if, the transaction is committed.
    pub(crate) fn signal(&mut self, signal: AccountSignal) {
        self.signals.push(signal);
    }

    pub(crate) async fn commit(self) -> Result<(), DbError> {
        self.open.commit(Committed::Account(self.signals)).await
    }

    /// Makes a workspace with a space and without members, and goes on inside it: call
    /// [`LockedTx::join`] next. Nobody else sees the new row before the commit, so it is as good as
    /// locked.
    ///
    /// A transaction announces one kind of change, so this fails if it has signals already.
    pub(crate) async fn new_workspace(
        mut self,
        name: &WorkspaceName,
        slug: &WorkspaceSlug,
        creator: UserId,
    ) -> Result<LockedTx, DbError> {
        if !self.signals.is_empty() {
            return Err(DbError::Internal(anyhow::anyhow!(
                "signals of accounts would be lost"
            )));
        }
        let workspace = WorkspaceId::generate();
        sqlx::query("INSERT INTO workspaces (id, name, slug, created_by) VALUES ($1, $2, $3, $4)")
            .bind(workspace.0)
            .bind(name.as_str())
            .bind(slug.as_str())
            .bind(creator.0)
            .execute(self.conn())
            .await?;
        // Nobody else knows the id yet, so this does not wait.
        self.open.turn = Some(self.open.db.queue.turn(workspace).await?);
        self.open.row = Row::New;
        let general = open_general(self.conn(), workspace, creator).await?;
        let entry = InstanceAudit::WorkspaceCreated { workspace, name };
        entry.record(self.conn(), Actor::Account(creator)).await?;
        Ok(LockedTx {
            open: self.open,
            workspace,
            signals: Vec::new(),
            general: Some(general),
        })
    }
}

/// A write that holds the lock of a workspace, by someone who need not be a member.
#[derive(Debug)]
pub(crate) struct LockedTx {
    open: Open,
    workspace: WorkspaceId,
    signals: Vec<WorkspaceSignal>,
    /// The list of the first space, in a workspace that this transaction makes. The first one to join
    /// gets full access to it.
    general: Option<AccessListId>,
}

impl LockedTx {
    pub(crate) fn conn(&mut self) -> &mut PgConnection {
        self.open.conn()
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

    /// The role that `user` has in the workspace, or `None` for somebody who is no member.
    pub(crate) async fn role_of(&mut self, user: UserId) -> Result<Option<WorkspaceRole>, DbError> {
        let role: Option<String> = sqlx::query_scalar(
            "SELECT role FROM memberships WHERE workspace_id = $1 AND user_id = $2",
        )
        .bind(self.workspace.0)
        .bind(user.0)
        .fetch_optional(self.conn())
        .await?;
        role.as_deref().map(decode).transpose()
    }

    /// Makes `user` a member with what comes with that, logs and announces it, and goes on in their
    /// name. The only place that adds a membership, so none can be added unseen.
    ///
    /// Refuses someone who is a member already as [`Refusal::ALREADY_A_MEMBER`]. The caller has
    /// established that the person behind the request is `user`, or has just made that account.
    pub(crate) async fn join(
        self,
        user: UserId,
        role: WorkspaceRole,
    ) -> Result<WorkspaceTx, DbError> {
        self.add(user, role, &WorkspaceAudit::MemberJoined { user, role })
            .await
    }

    /// The same for somebody who is in a group of the sign-in provider, which the log says.
    pub(crate) async fn join_by_group(
        self,
        user: UserId,
        role: WorkspaceRole,
    ) -> Result<WorkspaceTx, DbError> {
        self.add(
            user,
            role,
            &WorkspaceAudit::MemberJoinedByGroup { user, role },
        )
        .await
    }

    async fn add(
        mut self,
        user: UserId,
        role: WorkspaceRole,
        entry: &WorkspaceAudit<'_>,
    ) -> Result<WorkspaceTx, DbError> {
        let added = sqlx::query(
            "INSERT INTO memberships (workspace_id, user_id, role) VALUES ($1, $2, $3)
             ON CONFLICT (workspace_id, user_id) DO NOTHING",
        )
        .bind(self.workspace.0)
        .bind(user.0)
        .bind(role.as_str())
        .execute(self.conn())
        .await?;
        if added.rows_affected() == 0 {
            return Err(Refusal::ALREADY_A_MEMBER.into());
        }
        let general = self.general.take();
        let mut tx = WorkspaceTx {
            id: TxId::next(),
            scope: Scope::newcomer(self.workspace, user, role),
            locked: self,
        };
        welcome(&mut tx, general).await?;
        tx.audit(entry).await?;
        tx.signal(WorkspaceSignal::MembersChanged);
        tx.access_changed(Readers::People(vec![user]));
        Ok(tx)
    }

    /// Goes on in the name of `user`, who is a member already, with the role they have now. Writes
    /// nothing.
    ///
    /// Refuses somebody who is no member as [`Refusal::NO_WORKSPACE`]. The caller has established that the
    /// person behind the request is `user`, or that what is done in their name now is what they made an
    /// invite for.
    pub(crate) async fn go_on_as(mut self, user: UserId) -> Result<WorkspaceTx, DbError> {
        let role = self.role_of(user).await?.ok_or(Refusal::NO_WORKSPACE)?;
        Ok(WorkspaceTx {
            id: TxId::next(),
            scope: Scope::newcomer(self.workspace, user, role),
            locked: self,
        })
    }
}

/// A write by a member of the workspace, whose role was read after its lock was taken.
///
/// Its name is public because [`crate::tree`] and [`crate::access`] are. Only [`Db::write_in`],
/// [`LockedTx::join`] and [`LockedTx::go_on_as`] make one, and nothing outside this crate can call
/// those. The first of these two examples compiles, so nothing but `write_in` can be what is wrong with
/// the second.
///
/// ```
/// # use zettel_db::{Db, Scope};
/// async fn read(db: &Db, scope: &Scope) {
///     let _ = db.readable_lists(scope).await;
/// }
/// ```
///
/// ```compile_fail,E0624
/// # use zettel_db::{Db, Scope};
/// async fn read(db: &Db, scope: &Scope) {
///     let _ = db.write_in(scope).await;
/// }
/// ```
#[derive(Debug)]
pub struct WorkspaceTx {
    id: TxId,
    locked: LockedTx,
    scope: Scope,
}

/// Tells the transactions of this process apart. A value that was read in one holds it, because it may
/// be wrong in the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TxId(u64);

impl TxId {
    fn next() -> Self {
        static LAST: AtomicU64 = AtomicU64::new(0);
        Self(LAST.fetch_add(1, Ordering::Relaxed))
    }
}

impl WorkspaceTx {
    pub(crate) fn id(&self) -> TxId {
        self.id
    }

    pub(crate) fn conn(&mut self) -> &mut PgConnection {
        self.locked.conn()
    }

    /// Announces `signal` if, and only if, the transaction is committed.
    pub(crate) fn signal(&mut self, signal: WorkspaceSignal) {
        self.locked.signal(signal);
    }

    /// Announces that these people may be able to do more or less than before. The only place that does.
    /// Whoever is put on a list or taken off it has to be named, or meant by [`Readers::Everyone`].
    pub(crate) fn access_changed(&mut self, readers: Readers) {
        self.signal(WorkspaceSignal::AccessChanged(readers));
    }

    pub(crate) async fn commit(self) -> Result<(), DbError> {
        self.locked.commit().await
    }

    /// Ends the part of the transaction that is in this member's name, for [`LockedTx::go_on_as`] to go on
    /// in somebody else's. Pages and spaces that were read before are of no use after it.
    pub(crate) fn hand_over(self) -> LockedTx {
        self.locked
    }

    /// See [`LockedTx::role_of`].
    pub(crate) async fn role_of(&mut self, user: UserId) -> Result<Option<WorkspaceRole>, DbError> {
        self.locked.role_of(user).await
    }

    /// Who writes, with the role they have now.
    pub(crate) fn scope(&self) -> &Scope {
        &self.scope
    }

    /// `forbidden`, unless the caller still acts with `role` or more: see [`Scope::require`].
    pub(crate) fn require(&self, role: WorkspaceRole) -> Result<(), DbError> {
        self.scope.require(role).map_err(DbError::from)
    }

    /// Writes a line to the workspace's audit log, as part of this transaction and in the name of
    /// whoever it belongs to.
    pub(crate) async fn audit(&mut self, entry: &WorkspaceAudit<'_>) -> Result<(), DbError> {
        let workspace = self.scope.workspace_id();
        let line = entry.line(workspace);
        let (via, token) = self.scope.via();
        // The name of the token as it is now: the line outlives it.
        sqlx::query(
            "INSERT INTO audit_log (workspace_id, id, actor_id, action, subject_id, detail, via,
                                    token_id, token_name)
             SELECT $1, $2, $3, $4, $5, $6, $7, t.id, t.name
               FROM (VALUES ($8::uuid)) AS used (id)
               LEFT JOIN api_tokens t ON t.id = used.id AND t.workspace_id = $1",
        )
        .bind(workspace.0)
        .bind(AuditEntryId::generate().0)
        .bind(self.scope.user_id().0)
        .bind(line.action.as_str())
        .bind(line.subject)
        .bind(line.detail)
        .bind(via)
        .bind(token.map(|token| token.0))
        .execute(self.conn())
        .await?;
        Ok(())
    }
}

impl Db {
    /// A transaction outside any workspace.
    pub(crate) async fn write(&self) -> Result<WriteTx, DbError> {
        Ok(WriteTx {
            open: Open::begin(self, &self.pool, None, Row::Locked, Instant::now()).await?,
            signals: Vec::new(),
        })
    }

    /// A transaction that holds the workspace's lock, for someone who is no member yet.
    pub(crate) async fn write_as_invitee(
        &self,
        workspace: WorkspaceId,
    ) -> Result<LockedTx, DbError> {
        let began = Instant::now();
        // Before a connection is taken: see `queue.rs`.
        let turn = self.queue.turn(workspace).await?;
        let mut open = Open::begin(self, &self.pool, Some(turn), Row::Locked, began).await?;
        // A statement of its own: everything else is read by later ones, and so sees what was
        // committed while this one waited. One statement that locks and reads sees old rows.
        let found: Option<i32> =
            sqlx::query_scalar("SELECT 1 FROM workspaces WHERE id = $1 FOR NO KEY UPDATE")
                .bind(workspace.0)
                .fetch_optional(open.conn())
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
        let mut locked = self.write_as_invitee(scope.workspace_id()).await?;
        let scope = scope.hold(locked.conn()).await?;
        Ok(WorkspaceTx {
            id: TxId::next(),
            locked,
            scope,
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
pub(crate) mod tests;

#[cfg(test)]
#[path = "go_on_as_tests.rs"]
mod go_on_as_tests;

#[cfg(test)]
#[path = "commit_tests.rs"]
mod commit_tests;
