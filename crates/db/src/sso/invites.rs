//! Accepting an invite as somebody the provider knows.

use sqlx::PgConnection;
use zettel_api::{InviteToken, SsoFailure, UserId, WorkspaceSlug};

use super::person::ProviderPerson;
use super::sign_in::{Admit, SsoOutcome, SsoRules, SsoSession, account_of, begin_session};
use crate::codec::decode;
use crate::write::retry;
use crate::{Db, DbError, Refusal, SecretHash};

/// How far accepting an invite came.
enum Accepted {
    By(UserId, WorkspaceSlug),
    Refused(SsoFailure),
    /// They are in the workspace already. Nothing was changed, and the invite is still open.
    Member(WorkspaceSlug),
}

impl Db {
    /// Joins the workspace of an invite through the provider, with a new account for somebody who has
    /// none, and signs in. One transaction, so an invite makes at most one account.
    ///
    /// Somebody who is in the workspace already is signed in, and the invite stays open. So it does
    /// after every refusal.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn sso_accept_invite(
        &self,
        person: &ProviderPerson<'_>,
        rules: &SsoRules,
        invite: &SecretHash<InviteToken>,
        session: SsoSession<'_>,
    ) -> Result<SsoOutcome, DbError> {
        match retry(|| self.sso_accept_invite_once(person, rules, invite, session)).await? {
            Accepted::Refused(why) => Ok(SsoOutcome::Refused(why)),
            Accepted::Member(slug) => {
                let signed_in = self
                    .sso_sign_in(person, rules, Admit::Known, session)
                    .await?;
                Ok(match signed_in {
                    SsoOutcome::Done(user) => SsoOutcome::Joined(user, slug),
                    other @ (SsoOutcome::Joined(..) | SsoOutcome::Refused(_)) => other,
                })
            }
            Accepted::By(user, slug) => {
                // Of its own: a write in a workspace announces nothing about sessions. If this fails,
                // the browser's old session is left over, like after signing in with a password.
                if let Some(replaced) = session.replaces
                    && let Err(error) = self.end_session(replaced).await
                {
                    tracing::warn!(?error, "the session before this one goes on");
                }
                Ok(SsoOutcome::Joined(user, slug))
            }
        }
    }

    async fn sso_accept_invite_once(
        &self,
        person: &ProviderPerson<'_>,
        rules: &SsoRules,
        invite: &SecretHash<InviteToken>,
        session: SsoSession<'_>,
    ) -> Result<Accepted, DbError> {
        let (mut tx, open) = match self.open_invite(invite).await {
            Err(DbError::Refused(Refusal::LINK_INVALID)) => {
                return Ok(Accepted::Refused(SsoFailure::InviteInvalid));
            }
            opened => opened?,
        };
        let slug = slug_of(tx.conn(), invite).await?;
        // Whoever was invited may have an account, whatever the settings say about others.
        let user = match account_of(tx.conn(), person, Admit::Anyone).await? {
            Ok(user) => user,
            Err(why) => return Ok(Accepted::Refused(why)),
        };
        person
            .update(tx.conn(), user, rules.admin_group.as_deref())
            .await?;
        let mut tx = match open.accept(tx, user).await {
            Err(DbError::Refused(Refusal::ALREADY_A_MEMBER)) => return Ok(Accepted::Member(slug)),
            joined => joined?,
        };
        begin_session(tx.conn(), person, user, rules, session).await?;
        tx.commit().await?;
        Ok(Accepted::By(user, slug))
    }
}

async fn slug_of(
    conn: &mut PgConnection,
    invite: &SecretHash<InviteToken>,
) -> Result<WorkspaceSlug, DbError> {
    let slug: String = sqlx::query_scalar(
        "SELECT w.slug FROM workspaces w JOIN invites i ON i.workspace_id = w.id
          WHERE i.token_sha256 = $1",
    )
    .bind(invite.as_bytes())
    .fetch_one(conn)
    .await?;
    decode(slug)
}
