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

use std::pin::pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sqlx::{PgConnection, Postgres, Transaction};
use tokio::sync::oneshot;
use tokio::time::Instant;
use zettel_api::{
    AccessListId, AuditEntryId, UserId, WorkspaceId, WorkspaceName, WorkspaceRole, WorkspaceSlug,
};

use crate::access::{open_general, welcome};
use crate::codec::decode;
use crate::connect::STATEMENT_LIMIT;
use crate::queue::Turn;
use crate::{
    AccountSignal, Actor, Committed, Db, DbError, InstanceAudit, Readers, Refusal, Scope,
    WorkspaceAudit, WorkspaceSignal,
};

/// How long a write may take before its `COMMIT`, waiting included. After that it is undone.
const LIMIT_BEFORE_COMMIT: Duration = Duration::from_secs(12);
/// How much of that has to be left for another attempt. With less it would most likely do its work only to be
/// undone.
const LEAST_FOR_ANOTHER: Duration = Duration::from_secs(2);
/// How long the connection may take to say that nothing has failed so far.
const PROBE_LIMIT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 3 });
/// How long a `COMMIT` may take before its outcome counts as unknown. Tests do not wait that long.
///
/// Postgres checks every page that was changed here, so this is what decides how many pages one change may
/// have: see `MOST` in `tree::moves`.
const COMMIT_LIMIT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 12 });
/// The three together. Whoever stops waiting for a write earlier than that cannot say whether it was stored.
pub const WRITE_LIMIT: Duration = Duration::from_secs(12 + 3 + 12);
/// How often to ask whether a lost commit is over.
const ASK_AGAIN: Duration = Duration::from_secs(1);

/// An open transaction. Dropping it undoes it.
#[derive(Debug)]
struct Open {
    tx: Transaction<'static, Postgres>,
    db: Db,
    /// The turn in the workspace that this writes in. It ends when the change is announced.
    turn: Option<Turn>,
    row: Row,
    /// When the caller began to wait for this transaction.
    began: Instant,
}

/// Whether others can see the row of the workspace that a transaction writes in.
#[derive(Debug, Clone, Copy)]
enum Row {
    /// It holds the row's lock, if it writes in a workspace at all.
    Shared,
    /// The transaction made it. Until it is committed, asking for the lock finds nothing.
    New,
}

impl Open {
    /// Commits, then announces. Both happen in a task of their own, so a client that disconnects
    /// now cannot separate them: a revocation that is stored is also announced.
    async fn commit(self, committed: Committed) -> Result<(), DbError> {
        let commits = self.db.commits.clone();
        let (tell, told) = oneshot::channel();
        commits.spawn(self.commit_and_announce(committed, tell));
        told.await
            .unwrap_or_else(|gone| Err(DbError::Internal(gone.into())))
    }

    async fn commit_and_announce(mut self, committed: Committed, tell: Tell) {
        if let Err(undone) = self.check().await {
            let _ = tell.send(Err(undone));
            return;
        }
        let Self {
            tx, db, turn, row, ..
        } = self;
        let mut commit = Box::pin(tx.commit());
        let answer = tokio::time::timeout(COMMIT_LIMIT, &mut commit).await;
        let answer = answer.map(|answer| answer.map_err(DbError::from));
        // Whether the connection has answered, if only that it is lost.
        let (outcome, answered) = match answer {
            Ok(Err(lost)) if is_open(&lost) => (lost.into(), true),
            Ok(known) => {
                if known.is_ok() {
                    db.hub.announce(committed);
                }
                let _ = tell.send(known);
                return;
            }
            Err(elapsed) => {
                let error = anyhow::Error::from(elapsed).context("COMMIT does not answer");
                (error, false)
            }
        };
        // Postgres may or may not have committed.
        db.hub.announce(Committed::Resync);
        drop(turn);
        let _ = tell.send(Err(DbError::OutcomeUnknown(outcome)));
        let locked = match row {
            Row::Shared => committed.workspace_id(),
            Row::New => None,
        };
        let over = settle(&db, locked);
        if answered {
            over.await;
        } else {
            answer_or_over(&mut commit, over).await;
        }
        // Gives the connection back to the pool, which closes one that is silent.
        drop(commit);
        // The first one may have come before the commit landed, and whoever loaded the old state
        // then would never learn of a revocation.
        db.hub.announce(Committed::Resync);
    }

    /// Fails if a statement has failed. Postgres undoes such a transaction at `COMMIT` and calls
    /// that a success, so a caller that went on after an error would announce what never happened.
    ///
    /// Fails as well if there is not enough time left to wait for the answer to a `COMMIT`.
    async fn check(&mut self) -> Result<(), DbError> {
        if self.began.elapsed() > LIMIT_BEFORE_COMMIT {
            let error = anyhow::anyhow!("a write took too long before its COMMIT, and is undone");
            return Err(DbError::Unavailable(error));
        }
        let probe = sqlx::query("SELECT 1").execute(&mut *self.tx);
        match tokio::time::timeout(PROBE_LIMIT, probe).await {
            Ok(answer) => answer.map(drop).map_err(DbError::from),
            Err(elapsed) => {
                let error = anyhow::Error::from(elapsed);
                Err(DbError::Unavailable(error.context("nothing was committed")))
            }
        }
    }
}

/// Whether a `COMMIT` that failed like this may have been stored all the same.
fn is_open(failure: &DbError) -> bool {
    matches!(failure, DbError::Unavailable(_)) && !failure.is_retryable()
}

/// Tells the caller how the commit went. They may be gone.
type Tell = oneshot::Sender<Result<(), DbError>>;

/// Waits for the late answer to a `COMMIT`, or until it is known to be over without one: when the
/// connection has gone silent, there will never be an answer.
async fn answer_or_over(
    commit: &mut (impl Future<Output = Result<(), sqlx::Error>> + Unpin),
    over: impl Future<Output = ()>,
) {
    let mut over = pin!(over);
    let is_lost = tokio::select! {
        answer = commit => answer.is_err(),
        () = &mut over => false,
    };
    if is_lost {
        over.await;
    }
}

/// Waits until a commit that did not answer is over, one way or the other. `locked` is the workspace
/// whose lock it holds.
async fn settle(db: &Db, locked: Option<WorkspaceId>) {
    let Some(workspace_id) = locked else {
        // There is no lock to ask for. It is over at the latest when Postgres stops the statement,
        // and most likely much sooner, so tell everyone once more on the way.
        let soon = STATEMENT_LIMIT / 6;
        tokio::time::sleep(soon).await;
        db.hub.announce(Committed::Resync);
        tokio::time::sleep(STATEMENT_LIMIT - soon).await;
        return;
    };
    // The commit holds the workspace's lock until it is over.
    while let Err(DbError::Unavailable(_)) = db.write_as_invitee(workspace_id).await {
        if db.pool.is_closed() {
            return;
        }
        tokio::time::sleep(ASK_AGAIN).await;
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
    async fn open(&self, turn: Option<Turn>, began: Instant) -> Result<Open, DbError> {
        Ok(Open {
            tx: self.pool.begin().await?,
            db: self.clone(),
            turn,
            row: Row::Shared,
            began,
        })
    }

    /// A transaction outside any workspace.
    pub(crate) async fn write(&self) -> Result<WriteTx, DbError> {
        Ok(WriteTx {
            open: self.open(None, began()).await?,
            signals: Vec::new(),
        })
    }

    /// A transaction that holds the workspace's lock, for someone who is no member yet.
    pub(crate) async fn write_as_invitee(
        &self,
        workspace: WorkspaceId,
    ) -> Result<LockedTx, DbError> {
        let began = began();
        // Before a connection is taken: see `queue.rs`.
        let turn = self.queue.turn(workspace).await?;
        let mut open = self.open(Some(turn), began).await?;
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
        let mut locked = self.write_as_invitee(scope.workspace_id()).await?;
        let scope = scope.hold(locked.conn()).await?;
        Ok(WorkspaceTx {
            id: TxId::next(),
            locked,
            scope,
        })
    }
}

tokio::task_local! {
    /// When the first attempt of a [`retry`] began. A transaction that is opened outside of one has no
    /// attempts before it, and neither has one that a task of its own opens.
    static FIRST_ATTEMPT: Instant;
}

/// When the wait for a transaction that is opened now began.
fn began() -> Instant {
    FIRST_ATTEMPT
        .try_with(|began| *began)
        .unwrap_or_else(|_outside| Instant::now())
}

/// Runs `attempt`, a whole transaction, again when Postgres undid it to resolve a deadlock.
///
/// All attempts together have the time of one, so [`WRITE_LIMIT`] holds for the whole. When too little of it
/// is left for another, the last failure is the answer: it is known then that nothing was stored.
pub(crate) async fn retry<T, F, Fut>(attempt: F) -> Result<T, DbError>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, DbError>>,
{
    retry_within(LIMIT_BEFORE_COMMIT, attempt).await
}

/// `limit` is how long after the first attempt began the last one has to come to its `COMMIT`.
async fn retry_within<T, F, Fut>(limit: Duration, mut attempt: F) -> Result<T, DbError>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, DbError>>,
{
    let began = began();
    let last_start = limit.saturating_sub(LEAST_FOR_ANOTHER);
    let attempts = async {
        for _ in 0..2 {
            match attempt().await {
                Err(error) if error.is_retryable() && began.elapsed() < last_start => {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                outcome => return outcome,
            }
        }
        attempt().await
    };
    FIRST_ATTEMPT.scope(began, attempts).await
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
