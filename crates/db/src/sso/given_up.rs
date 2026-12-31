//! An account that the provider's list made, that nobody has ever used, and that is in the way of the person's own one.
//!
//! Whoever has an account here with another address than at the provider is somebody new for the list, and gets a second
//! one. If they then connect their own account, with a session of it or its password, and prove at the provider that they
//! are the same person there, the connection moves to it. Nobody has ever been in the other one, so nothing of anybody is
//! in it. But others may have done something with it:
//!
//! | What it can have by then | What becomes of it |
//! | --- | --- |
//! | workspaces and groups by rules, and a role that an admin changed | it leaves them. The person's own account is in them by the same rules a moment later, with the role that those say |
//! | groups that somebody put it in by hand, spaces and pages that somebody shared with it | goes with the membership. It has to be shared with the person once more: whoever did it chose this account, and not the other one |
//! | its private space | goes, because it is empty |
//! | its name in a "person" column of a database, a mention, a note in its inbox | stays as it is written |
//! | that it is the only owner of a workspace | it stays there, disabled, until somebody else is one |
//! | an admin enables it before it has left everything | it is somebody's again, and leaves nothing more |
//! | the address that it is called by | stays with it: no account is ever deleted |
//!
//! **What it cannot be:** an account with a password, an API token, or a session now or before; one that an admin has made
//! an admin or has disabled; and one that a person made by signing in. Such an account is somebody's, and stays connected.
//!
//! The account is disabled in the transaction that moves the connection, so nobody is in twice. It leaves its workspaces in
//! one transaction each, and who is still to do so is written down (`sso_given_up`).

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{DisabledBy, UserId, WorkspaceId, WorkspaceRole};

use super::person::ProviderPerson;
use crate::identity::disabling::disable_account;
use crate::identity::locks::lock_enabled;
use crate::once::Unnamed;
use crate::steps::{in_time, statement};
use crate::tenancy::{finish_people, has_other_owners, take_out};
use crate::write::{WriteTx, retry};
use crate::{Actor, Db, DbError, InstanceAudit, Readers, Refusal, WorkspaceAudit};

/// Who has the person's connection at the moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Holder {
    Nobody,
    /// An account that can give it up.
    Unused(UserId),
    Somebody,
    /// Nobody may have it: the provider's list has the person as gone.
    Gone,
}

impl ProviderPerson<'_> {
    /// Whoever connects an account that exists asks this first, and acts on it.
    pub(super) async fn holder(&self, conn: &mut PgConnection) -> Result<Holder, DbError> {
        if self.is_listed_as_gone(&mut *conn).await? {
            return Ok(Holder::Gone);
        }
        let row: Option<(Uuid, bool)> = sqlx::query_as(
            "SELECT u.id, i.made_by_list AND i.last_used_at IS NULL AND u.password_hash IS NULL
                      AND u.instance_role <> 'admin' AND u.disabled_at IS NULL
                      AND NOT EXISTS (SELECT 1 FROM sessions s WHERE s.user_id = u.id)
                      AND NOT EXISTS (SELECT 1 FROM api_tokens t WHERE t.user_id = u.id)
               FROM identities i JOIN users u ON u.id = i.user_id
              WHERE i.issuer = $1 AND i.subject = $2",
        )
        .bind(self.issuer)
        .bind(self.subject)
        .fetch_optional(conn)
        .await?;
        Ok(match row {
            None => Holder::Nobody,
            Some((user, true)) => Holder::Unused(UserId(user)),
            Some((_, false)) => Holder::Somebody,
        })
    }
}

/// Locks both accounts, in the order in which everybody does who locks several.
pub(super) async fn lock_both(
    conn: &mut PgConnection,
    user: UserId,
    other: Holder,
) -> Result<(), DbError> {
    let Holder::Unused(other) = other else {
        return Ok(());
    };
    sqlx::query("SELECT 1 FROM users WHERE id IN ($1, $2) ORDER BY id FOR NO KEY UPDATE")
        .bind(user.0)
        .bind(other.0)
        .execute(conn)
        .await?;
    Ok(())
}

/// Moves the connection of `person` from `unused` to `user`. Both are locked, and `user` is connected to nobody there.
pub(super) async fn take_over(
    tx: &mut WriteTx,
    person: &ProviderPerson<'_>,
    unused: UserId,
    user: UserId,
) -> Result<(), DbError> {
    // The name was the other account's, and theirs is their own.
    sqlx::query(
        "UPDATE identities
            SET user_id = $3, name = NULL, email = coalesce($4, email), made_by_list = FALSE,
                follow_due_at = clock_timestamp()
          WHERE issuer = $1 AND subject = $2",
    )
    .bind(person.issuer)
    .bind(person.subject)
    .bind(user.0)
    .bind(person.email.map(zettel_api::EmailAddress::as_str))
    .execute(tx.conn())
    .await?;
    disable_account(tx, unused, DisabledBy::Admin).await?;
    sqlx::query("INSERT INTO sso_given_up (user_id, for_user_id) VALUES ($1, $2)")
        .bind(unused.0)
        .bind(user.0)
        .execute(tx.conn())
        .await?;
    InstanceAudit::SsoAccountGivenUp { user: unused }
        .record(tx.conn(), Actor::Account(user))
        .await
}

/// An admin has enabled the account, so it is somebody's again, and leaves nothing any more.
pub(crate) async fn keep_after_all(conn: &mut PgConnection, user: UserId) -> Result<(), DbError> {
    sqlx::query("DELETE FROM sso_given_up WHERE user_id = $1")
        .bind(user.0)
        .execute(conn)
        .await?;
    Ok(())
}

impl Db {
    /// Lets every account that was given up leave the workspaces that it is in. Run it again and again: one that is the
    /// only owner of a workspace leaves it as soon as somebody else is one. Each workspace is a step of its own.
    ///
    /// # Errors
    ///
    /// Fails if a query fails. What is done stays done.
    pub async fn empty_given_up(&self) -> Result<(), DbError> {
        let places = sqlx::query_as(
            "SELECT m.workspace_id, m.user_id FROM sso_given_up g JOIN memberships m ON m.user_id = g.user_id
              ORDER BY m.user_id, m.workspace_id",
        );
        let places: Vec<(Uuid, Uuid)> = statement(places.fetch_all(&self.pool)).await?;
        for (workspace, user) in places {
            let leaving = retry(|| self.leave_once(WorkspaceId(workspace), UserId(user)));
            in_time(leaving).await?;
        }
        let over = sqlx::query(
            "DELETE FROM sso_given_up g
              WHERE NOT EXISTS (SELECT 1 FROM memberships m WHERE m.user_id = g.user_id)",
        );
        statement(over.execute(&self.pool)).await?;
        Ok(())
    }

    async fn leave_once(&self, workspace: WorkspaceId, user: UserId) -> Result<(), DbError> {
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
        let has_others: bool =
            sqlx::query_scalar(concat!("SELECT ", has_other_owners!("$1", "$2")))
                .bind(workspace.0)
                .bind(user.0)
                .fetch_one(tx.conn())
                .await?;
        if role == WorkspaceRole::Owner && !has_others {
            return Ok(());
        }
        let mut tx = tx.go_on_as(user).await?;
        take_out(&mut tx, user).await?;
        tx.audit(&WorkspaceAudit::MemberGivenUp { user }).await?;
        finish_people(&mut tx, Some(Readers::People(vec![user]))).await?;
        tx.commit().await
    }
}
