//! Which spaces the assistant may read.

use zettel_api::{
    AccessLevel, ApiErrorCode, Space, SpaceAssistant, SpaceId, SpaceKind, UserId, WorkspaceRole,
};

use crate::access::space_of;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Refusal, Scope, WorkspaceAudit, WorkspaceSignal};

/// Whether the assistant may read a space of the table `$space`. A private one is closed when nobody owns it any
/// more: whoever opened it has left, and could not close it.
macro_rules! is_open {
    ($space:literal) => {
        concat!(
            "(",
            $space,
            ".assistant = 'open' AND (",
            $space,
            ".kind = 'team' OR ",
            $space,
            ".owner_id IS NOT NULL))"
        )
    };
}
pub(crate) use is_open;

/// Whoever took over a private space can read it, but the text is not theirs to give away.
const NOT_YOURS: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "only the owner of a private space opens it to the assistant or closes it",
);

/// For somebody who becomes a guest, and so has no say about their private space any more, which an admin may take
/// over: closes it, and drops what they have agreed to. As a member again they are asked anew.
pub(crate) async fn withdraw_all(tx: &mut WorkspaceTx, user: UserId) -> Result<(), DbError> {
    let workspace = tx.scope().workspace_id();
    sqlx::query("UPDATE spaces SET assistant = 'closed' WHERE workspace_id = $1 AND owner_id = $2")
        .bind(workspace.0)
        .bind(user.0)
        .execute(tx.conn())
        .await?;
    sqlx::query("DELETE FROM ai_agreements WHERE workspace_id = $1 AND user_id = $2")
        .bind(workspace.0)
        .bind(user.0)
        .execute(tx.conn())
        .await?;
    Ok(())
}

impl Db {
    /// Opens a space to the assistant, or closes it. What is in place already is not logged again.
    ///
    /// # Errors
    ///
    /// `forbidden` for a guest, [`Refusal::NO_SPACE`] or [`Refusal::LEVEL_TOO_LOW`] below full access, `conflict`
    /// for the private space of somebody else. Otherwise fails if a query fails.
    pub async fn set_space_assistant(
        &self,
        scope: &Scope,
        space: SpaceId,
        assistant: SpaceAssistant,
    ) -> Result<Space, DbError> {
        retry(|| self.set_space_assistant_once(scope, space, assistant)).await
    }

    async fn set_space_assistant_once(
        &self,
        scope: &Scope,
        space: SpaceId,
        assistant: SpaceAssistant,
    ) -> Result<Space, DbError> {
        let mut tx = self.write_in(scope).await?;
        // Somebody who is made a guest at this moment has waited for that. Their private space was closed then,
        // and an admin may take it over: it is not theirs to open again.
        tx.require(WorkspaceRole::Member)?;
        let locked = tx.space(space, AccessLevel::Full).await?;
        let is_team = match locked.kind() {
            SpaceKind::Team => true,
            SpaceKind::Private { owner } if owner == Some(scope.user_id()) => false,
            SpaceKind::Private { .. } => return Err(NOT_YOURS.into()),
        };
        let changed = sqlx::query(
            "UPDATE spaces SET assistant = $3 WHERE workspace_id = $1 AND id = $2 AND assistant <> $3",
        )
        .bind(scope.workspace_id().0)
        .bind(space.0)
        .bind(assistant.as_str())
        .execute(tx.conn())
        .await?;
        if changed.rows_affected() > 0 {
            if is_team {
                tx.audit(&match assistant {
                    SpaceAssistant::Open => WorkspaceAudit::SpaceOpenedToAssistant { space },
                    SpaceAssistant::Closed => WorkspaceAudit::SpaceClosedToAssistant { space },
                })
                .await?;
            }
            tx.signal(WorkspaceSignal::SpacesChanged(locked.access_list_id()));
        }
        let space = space_of(&mut tx, space).await?;
        tx.commit().await?;
        Ok(space)
    }
}
