//! The way into a workspace for somebody who comes with a session or a token.

use std::sync::Arc;

use zettel_api::{PublicConsent, WorkspaceId};

use super::{EnteredWith, Scope};
use crate::assistant::assistant_may_ask;
use crate::principal::{Arrival, Place};
use crate::{Credential, Db, DbError, Principal, Refusal};

impl Db {
    /// Lets a caller into a workspace.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_WORKSPACE`] if there is no such workspace, the caller is not a member, or the
    /// caller is an API token for another one. For the assistant also [`Refusal::ASSISTANT_OFF`] and
    /// [`Refusal::ASSISTANT_NOT_AGREED`]. Otherwise fails if the query fails.
    pub async fn enter(
        &self,
        principal: &Principal,
        workspace: WorkspaceId,
    ) -> Result<Scope, DbError> {
        let role: Option<String> = sqlx::query_scalar(
            "SELECT m.role FROM memberships m WHERE m.workspace_id = $1 AND m.user_id = $2",
        )
        .bind(workspace.0)
        .bind(principal.user_id().0)
        .fetch_optional(&self.pool)
        .await?;
        let place = Place::read(Some(workspace), role.as_deref())?;
        self.admit(principal, place).await
    }

    /// The same for a caller of whom it is known already what they are in the workspace that they ask for. Gives them back
    /// beside what they may do there.
    ///
    /// # Errors
    ///
    /// As [`Db::enter`].
    pub async fn let_in(&self, arrival: Arrival) -> Result<(Principal, Scope), DbError> {
        let scope = self.admit(arrival.caller(), arrival.place()).await?;
        Ok((arrival.into_caller(), scope))
    }

    /// The one way into a workspace for a credential.
    async fn admit(&self, principal: &Principal, place: Place) -> Result<Scope, DbError> {
        let Place::MemberOf(workspace, role) = place else {
            return Err(Refusal::NO_WORKSPACE.into());
        };
        let entered_with = match principal.credential() {
            Credential::Session { id, .. } => EnteredWith::Session(*id),
            Credential::Token { workspace_id, .. } if *workspace_id != workspace => {
                return Err(Refusal::NO_WORKSPACE.into());
            }
            Credential::Token {
                id,
                scope,
                space,
                via,
                ..
            } => EnteredWith::Token {
                id: *id,
                scope: *scope,
                space: *space,
                via: *via,
                activity: None,
            },
            Credential::Assistant { session } => {
                assistant_may_ask(&self.pool, workspace, principal.user_id()).await?;
                EnteredWith::Assistant(*session)
            }
        };
        Ok(Scope {
            workspace_id: workspace,
            user_id: principal.user_id(),
            role,
            entered_with,
            change: principal.change(),
            public_links: self.public_links,
            origin: Arc::clone(&self.origin),
            publishing: PublicConsent::Ask,
        })
    }

    /// The caller as they are in the workspace now. For what has been going on for a while, such as a download
    /// or an export: whoever was let in an hour ago may have left since.
    ///
    /// # Errors
    ///
    /// [`Refusal::SIGN_IN_FIRST`] for a session or a token that is not valid any more, and
    /// [`Refusal::NO_WORKSPACE`] for someone who has left. Otherwise fails if a query fails.
    pub async fn enter_again(&self, scope: &Scope) -> Result<Scope, DbError> {
        let mut conn = self.pool.acquire().await?;
        scope.hold(&mut conn).await
    }
}
