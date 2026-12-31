//! Transactions: who may write, in what order, and what is announced afterwards.
//!
//! Every function that writes inside a workspace takes a [`Scope`], opens [`crate::Db::write_in`], decides
//! what is allowed from what it reads there, and commits. Those writers wait for each other, first in
//! this process and then by the lock on the workspace's row, so nothing a decision rests on can
//! change under it. Nor can what the request was sent with: see [`Scope::hold`].
//!
//! Every transaction takes its locks in this order, and skips those it does not need. Whoever changes the list of the
//! sign-in provider or its secret has the row of `scim_access` before all of them, and so has whoever connects an account:
//!
//! 1. `instance_settings`, for whoever claims the server, changes who is an admin or makes a workspace, and
//!    for an admin of the server who adds, changes or deletes a connection to a provider of language models,
//!    or notes what a check of one found (`assistant::connections`): they take turns there,
//! 2. the workspace. One that the transaction makes is no lock to wait for, so it can come after `users`,
//! 3. `users`,
//! 4. sessions, and then API tokens. A password reset deletes them in this order, each in a
//!    statement of its own, so that it sees a token that a session made while the reset waited,
//! 5. `sso_attempts`, `sso_pending_links`, `sso_refresh_tokens` and `identities`. All of them belong to an account, and
//!    whoever changes one that others can see holds that account's lock. `sso_app_sign_ins` comes before
//!    `users`, because it can be about somebody who has no account yet (`sso/app.rs`), and so does the person's row on
//!    the provider's list (`scim_people`). The change of a rule has the
//!    tokens of everybody without their accounts, as the last thing before its commit (`sso/rules/edit.rs`),
//! 6. the row of a connection in `ai_connections`. The admin of the server who changes or deletes it has
//!    it `FOR UPDATE` (`assistant::told::lock`), after `instance_settings`. An admin of a workspace who
//!    chooses it has it `FOR KEY SHARE`, after the workspace, in a statement of its own before the one that
//!    asks whether it is offered (`assistant::workspace`). After it nobody takes one of the locks above with a
//!    statement of its own,
//! 7. everything else. Spaces, access lists and pages are changed by nobody who does not hold the
//!    workspace's lock, so there is no order to keep among them: one statement may lock lists and pages
//!    together, as `tree::relabel` does. A write without that lock, such as a visit, therefore changes
//!    none of the three. `ai_workspaces` is not among those: see below.
//!
//! Before all of these comes the row with the name of the change (see `once`), for which nobody waits but the
//! same request that arrives a second time. It refers to the account's row, which therefore cannot be deleted
//! meanwhile. Nobody who changes that row waits for this.
//!
//! Three transactions write to the log of a workspace whose lock they do not hold, with
//! `audit::record_apart`: a password reset, which ends the invites of whoever made them (see
//! `end_all_invites_of`), the end of public links with the account of whoever kept them (`public::ends`), and an
//! admin of the server whose change takes a connection or a model away from workspaces, or sends their
//! text elsewhere (`assistant::told::tell_workspaces`). The last one also deletes the rows of those
//! workspaces in `ai_workspaces`. So that table is written under two different locks: by the workspace's
//! own admins under the workspace's lock, and by the admin of the server under the connection's. They meet
//! at the connection, which is why whoever chooses takes it before they ask anything about it. A new
//! writer of `ai_workspaces` under the workspace's lock that decides from a row of `ai_connections` or
//! `ai_models` has to take it as well.
//!
//! All three break the order on purpose. The line refers to the workspace's row, and so asks for a share
//! of that row late: after the reset has deleted invites, after the admin of the server has the connection.
//! That waits for no writer of the workspace, whose lock leaves the key of the row alone, but it waits
//! for whoever deletes the workspace, who holds the row and wants the invites, or the rows that say which
//! connections the workspace may use. Postgres then undoes one of the two, and [`retry`] runs it again:
//! `reset_password`, `delete_workspace` and every change of a connection need it.
//!
//! What is on pages is written by [`ApartTx`], which takes no lock of the workspace.

mod apart;
mod attempts;
mod commit;
mod lasting;
mod open;
mod places;
mod told;

use std::sync::atomic::{AtomicU64, Ordering};

use sqlx::PgConnection;
use zettel_api::{
    AccessListId, AuditEntryId, GroupRule, InstanceRole, Made, UserId, WorkspaceId, WorkspaceName,
    WorkspaceRole, WorkspaceSlug,
};

use crate::access::{open_general, welcome};
use crate::audit::record_apart;
use crate::codec::decode;
use crate::public::{Ended, end_dead_links, may_end_links};
use crate::tenancy::{LetInBy, keep_let_in};
use crate::{
    AccountSignal, Actor, Committed, DbError, InstanceAudit, Readers, Refusal, Scope,
    WorkspaceAudit, WorkspaceSignal,
};
pub(crate) use apart::ApartTx;
pub(crate) use attempts::retry;
use commit::Open;
pub use commit::WRITE_LIMIT;
pub(crate) use lasting::{Ready, undo, waits_for_nothing};
#[cfg(test)]
pub(crate) use places::MOST_LEFT_BEHIND;
pub(crate) use places::{Lane, Places};
pub(crate) use told::Subject;
use told::{Told, conclude};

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

    /// See [`Open::is_by`].
    pub(crate) async fn is_by(&mut self, user: UserId) -> Result<(), DbError> {
        self.open.is_by(user).await
    }

    /// Announces `signal` if, and only if, the transaction is committed.
    pub(crate) fn signal(&mut self, signal: AccountSignal) {
        self.signals.push(signal);
    }

    /// Announces `signal` in a workspace as well, after the commit and after the signals of accounts. For an admin
    /// of the server who changes what several workspaces use, and holds the lock of none of them: nobody may decide
    /// by what this transaction reads of a workspace.
    pub(crate) fn signal_in(&mut self, id: WorkspaceId, signal: WorkspaceSignal) {
        let signals = vec![signal];
        self.open.also.push(Committed::Workspace { id, signals });
    }

    /// Has these workspaces looked at once more after the commit, with their locks: see `public/due.rs`.
    pub(crate) fn look_again_at_links(&mut self, ended: Ended) {
        self.open.links = ended;
    }

    /// Says what is new on the server, for whoever asks for the same change a second time.
    pub(crate) fn tell_made(&mut self, made: Made) {
        self.open.made = Some((made, None));
    }

    pub(crate) async fn commit(self) -> Result<(), DbError> {
        self.open.commit(Committed::Account(self.signals)).await
    }

    /// Makes a workspace with a space and without members, and goes on inside it: call
    /// [`LockedTx::join`] next. Nobody else sees the new row before the commit, so it is as good as
    /// locked.
    ///
    /// `role` is what the creator is on the server at this moment.
    ///
    /// A transaction announces one kind of change, so this fails if it has signals already.
    pub(crate) async fn new_workspace(
        mut self,
        name: &WorkspaceName,
        slug: &WorkspaceSlug,
        (creator, role): (UserId, InstanceRole),
    ) -> Result<LockedTx, DbError> {
        if !self.signals.is_empty() {
            return Err(DbError::Internal(anyhow::anyhow!(
                "signals of accounts would be lost"
            )));
        }
        let workspace = WorkspaceId::generate();
        sqlx::query(
            "INSERT INTO workspaces (id, name, slug, created_by, made_by_admin)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(workspace.0)
        .bind(name.as_str())
        .bind(slug.as_str())
        .bind(creator.0)
        .bind(role == InstanceRole::Admin)
        .execute(self.conn())
        .await?;
        // Nobody else knows the id yet, so this does not wait.
        self.open.turn = Some(self.open.db.queue.turn(workspace).await?);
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

    /// See [`Open::is_by`].
    pub(crate) async fn is_by(&mut self, user: UserId) -> Result<(), DbError> {
        self.open.is_by(user).await
    }

    /// Announces `signal` if, and only if, the transaction is committed.
    pub(crate) fn signal(&mut self, signal: WorkspaceSignal) {
        self.signals.push(signal);
    }

    pub(crate) async fn commit(mut self) -> Result<(), DbError> {
        if may_end_links(&self.signals) {
            let workspace = self.workspace;
            let ended = end_dead_links(self.conn(), workspace).await?;
            for entry in &ended.log {
                record_apart(self.conn(), workspace, entry, None).await?;
            }
            self.signals.extend(ended.signals);
        }
        self.store().await
    }

    /// Commits what has been looked at already.
    async fn store(self) -> Result<(), DbError> {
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
        let entry = WorkspaceAudit::MemberJoined { user, role };
        self.add(user, (role, LetInBy::People), &entry).await
    }

    /// The same for somebody who is in a group of the sign-in provider. The log says by which rule. The
    /// caller stores what the rules gave: without that, it would be a membership by hand.
    pub(crate) async fn join_by_group(
        self,
        user: UserId,
        role: WorkspaceRole,
        rule: &GroupRule,
    ) -> Result<WorkspaceTx, DbError> {
        let entry = WorkspaceAudit::MemberJoinedByGroup { user, role, rule };
        self.add(user, (role, LetInBy::Rule), &entry).await
    }

    async fn add(
        mut self,
        user: UserId,
        (role, by): (WorkspaceRole, LetInBy),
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
        let workspace = self.workspace;
        keep_let_in(self.conn(), workspace, user, (role, by)).await?;
        let general = self.general.take();
        let mut tx = WorkspaceTx {
            id: TxId::next(),
            scope: Scope::newcomer(self.workspace, user, role),
            locked: self,
            told: Told::default(),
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
            told: Told::default(),
        })
    }
}

/// A write by a member of the workspace, whose role was read after its lock was taken.
///
/// Its name is public because [`crate::tree`] and [`crate::access`] are. Only [`crate::Db::write_in`],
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
    told: Told,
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
    /// Changes nothing, and has let go of all that it locked when this is over: see [`undo`].
    pub(crate) async fn undo(self) {
        self.locked.open.undo().await;
    }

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

    /// Ends the public links that nobody answers for after it, whatever it was that it did: see
    /// [`crate::public`].
    pub(crate) async fn commit(mut self) -> Result<(), DbError> {
        self.conclude().await?;
        self.locked.store().await
    }

    /// Commits the half of a change whose other half somebody else stores, and announces nothing: what there
    /// is to announce is given back, for whoever knows that the whole change is stored. Until then nobody
    /// may see what this has written, which is for the statements that read it to hold.
    pub(crate) async fn commit_unannounced(mut self) -> Result<Vec<WorkspaceSignal>, DbError> {
        self.conclude().await?;
        let signals = std::mem::take(&mut self.locked.signals);
        self.locked.store().await?;
        Ok(signals)
    }

    /// Everything before the commit itself.
    async fn conclude(&mut self) -> Result<(), DbError> {
        let made = conclude(self).await?;
        self.locked.open.made = made.map(|made| (made, Some(self.locked.workspace)));
        if may_end_links(&self.locked.signals) {
            let workspace = self.scope.workspace_id();
            let ended = end_dead_links(self.conn(), workspace).await?;
            for entry in &ended.log {
                self.audit(entry).await?;
            }
            self.locked.signals.extend(ended.signals);
        }
        Ok(())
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

#[cfg(test)]
#[path = "write_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "go_on_as_tests.rs"]
mod go_on_as_tests;

#[cfg(test)]
#[path = "commit_tests.rs"]
mod commit_tests;
