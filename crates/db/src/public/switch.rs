//! Whether a workspace has public links at all.

use zettel_api::{ApiErrorCode, PublicLinksAllowed, PublicLinksSwitch, WorkspaceId, WorkspaceRole};

use super::ends::log_ends;
use crate::audit::LinkEnd;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Refusal, Scope, WorkspaceAudit};

impl Refusal {
    /// For whoever would make a public link where there are none.
    pub const PUBLIC_LINKS_OFF: Self =
        Self::new(ApiErrorCode::Forbidden, "public links are turned off here");
}

const SWITCH: &str = "SELECT public_links FROM workspaces WHERE id = $1";

/// Refuses as [`Refusal::PUBLIC_LINKS_OFF`]. The lock on the workspace keeps the switch as it is.
pub(super) async fn require_on(tx: &mut WorkspaceTx) -> Result<(), DbError> {
    let is_on: bool = sqlx::query_scalar(SWITCH)
        .bind(tx.scope().workspace_id().0)
        .fetch_one(tx.conn())
        .await?;
    if is_on && tx.scope().public_links() == PublicLinksSwitch::On {
        Ok(())
    } else {
        Err(Refusal::PUBLIC_LINKS_OFF.into())
    }
}

impl Db {
    pub(super) async fn public_links_allowed(
        &self,
        workspace: WorkspaceId,
    ) -> Result<PublicLinksAllowed, DbError> {
        let is_on: Option<bool> = sqlx::query_scalar(SWITCH)
            .bind(workspace.0)
            .fetch_optional(&self.pool)
            .await?;
        let is_on = is_on.ok_or(Refusal::NO_WORKSPACE)?;
        Ok(match (self.public_links, is_on) {
            (PublicLinksSwitch::Off, _) => PublicLinksAllowed::OffOnServer,
            (PublicLinksSwitch::On, true) => PublicLinksAllowed::Yes,
            (PublicLinksSwitch::On, false) => PublicLinksAllowed::OffInWorkspace,
        })
    }

    /// Turns public links on or off for the whole workspace. Off ends every one that there is, and turning them on
    /// again brings none back. What is in place already is not logged again.
    ///
    /// # Errors
    ///
    /// `forbidden` below admin. Otherwise fails if a query fails.
    pub async fn set_public_links(
        &self,
        scope: &Scope,
        to: PublicLinksSwitch,
    ) -> Result<(), DbError> {
        retry(|| self.set_public_links_once(scope, to)).await
    }

    async fn set_public_links_once(
        &self,
        scope: &Scope,
        to: PublicLinksSwitch,
    ) -> Result<(), DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.require(WorkspaceRole::Admin)?;
        let workspace = scope.workspace_id();
        let changed = sqlx::query(
            "UPDATE workspaces SET public_links = $2 WHERE id = $1 AND public_links <> $2",
        )
        .bind(workspace.0)
        .bind(to == PublicLinksSwitch::On)
        .execute(tx.conn())
        .await?;
        if changed.rows_affected() == 0 {
            return tx.commit().await;
        }
        tx.audit(&match to {
            PublicLinksSwitch::On => WorkspaceAudit::PublicLinksTurnedOn,
            PublicLinksSwitch::Off => WorkspaceAudit::PublicLinksTurnedOff,
        })
        .await?;
        if to == PublicLinksSwitch::Off {
            let ended = sqlx::query_as(
                "DELETE FROM public_links WHERE workspace_id = $1 RETURNING page_id, shows",
            );
            let ended = ended.bind(workspace.0).fetch_all(tx.conn()).await?;
            log_ends(&mut tx, ended, LinkEnd::TurnedOff).await?;
        }
        tx.commit().await
    }
}
