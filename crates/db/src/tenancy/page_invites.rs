//! Invites to a single page, for whoever has full access to it. Their role in the workspace does not count,
//! and an admin without access to the page learns nothing of them.

use zettel_api::{
    AccessLevel, Invite, InviteGrant, InviteId, InviteToken, NewGuestInvite, PageId, Timestamp,
};

use super::invites::{InvitedTo, list, renew, revoke, store};
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, PageAccess, Refusal, Scope, SecretHash};

/// Makes sure that the caller has full access to a page, which may be in the trash.
async fn require_full_access(tx: &mut WorkspaceTx, page: PageId) -> Result<(), DbError> {
    match tx.live_page(page, AccessLevel::Full).await {
        // The level is looked at first, so they have it.
        Ok(_) | Err(DbError::Refused(Refusal::PAGE_TRASHED)) => Ok(()),
        Err(refused) => Err(refused),
    }
}

impl Db {
    /// The invites to a page, newest first. Those that were accepted or expired over 30 days ago are left
    /// out.
    ///
    /// # Errors
    ///
    /// [`Refusal::LEVEL_TOO_LOW`] below full access. Otherwise fails if the query fails.
    pub async fn page_invites(&self, access: &PageAccess) -> Result<Vec<Invite>, DbError> {
        if access.level() < AccessLevel::Full {
            return Err(Refusal::LEVEL_TOO_LOW.into());
        }
        let (workspace, to) = (
            access.scope().workspace_id(),
            InvitedTo::Page(access.page_id()),
        );
        let mut conn = self.pool.acquire().await?;
        list(&mut conn, workspace, to).await
    }

    /// Makes an invite to a page, whose link holds the secret behind `token`. It works for as long as the
    /// caller has full access to the page.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_PAGE`], [`Refusal::LEVEL_TOO_LOW`] below full access, and [`Refusal::PAGE_TRASHED`].
    /// Otherwise fails if a query fails.
    pub async fn create_page_invite(
        &self,
        scope: &Scope,
        page: PageId,
        new: &NewGuestInvite,
        token: &SecretHash<InviteToken>,
    ) -> Result<Invite, DbError> {
        retry(|| self.create_page_invite_once(scope, page, new, token)).await
    }

    async fn create_page_invite_once(
        &self,
        scope: &Scope,
        page: PageId,
        new: &NewGuestInvite,
        token: &SecretHash<InviteToken>,
    ) -> Result<Invite, DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.live_page(page, AccessLevel::Full).await?;
        let grant = InviteGrant::Page {
            page_id: page,
            level: new.level,
        };
        let invite = store(&mut tx, grant, (&new.label, new.lifetime), token).await?;
        tx.commit().await?;
        Ok(invite)
    }

    /// Replaces the link of an open invite to a page, and returns when it expires, which stays the same.
    /// The invite is the caller's from now on.
    ///
    /// # Errors
    ///
    /// As [`Db::create_page_invite`]. `not_found` for an invite that is not to this page, `conflict` for one
    /// that was accepted or has expired. Otherwise fails if a query fails.
    pub async fn renew_page_invite_link(
        &self,
        scope: &Scope,
        page: PageId,
        id: InviteId,
        token: &SecretHash<InviteToken>,
    ) -> Result<Timestamp, DbError> {
        retry(|| self.renew_page_invite_link_once(scope, page, id, token)).await
    }

    async fn renew_page_invite_link_once(
        &self,
        scope: &Scope,
        page: PageId,
        id: InviteId,
        token: &SecretHash<InviteToken>,
    ) -> Result<Timestamp, DbError> {
        let mut tx = self.write_in(scope).await?;
        // The new link would not work while the page is in the trash.
        tx.live_page(page, AccessLevel::Full).await?;
        let expires_at = renew(&mut tx, InvitedTo::Page(page), id, token).await?;
        tx.commit().await?;
        Ok(expires_at)
    }

    /// Deletes an invite to a page, so that its link stops working. The page may be in the trash.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_PAGE`] and [`Refusal::LEVEL_TOO_LOW`] below full access. `not_found` for an invite that
    /// is not to this page, `conflict` for one that was accepted: whoever used it is on the page's list.
    /// Otherwise fails if a query fails.
    pub async fn revoke_page_invite(
        &self,
        scope: &Scope,
        page: PageId,
        id: InviteId,
    ) -> Result<(), DbError> {
        retry(|| self.revoke_page_invite_once(scope, page, id)).await
    }

    async fn revoke_page_invite_once(
        &self,
        scope: &Scope,
        page: PageId,
        id: InviteId,
    ) -> Result<(), DbError> {
        let mut tx = self.write_in(scope).await?;
        require_full_access(&mut tx, page).await?;
        revoke(&mut tx, InvitedTo::Page(page), id).await?;
        tx.commit().await
    }
}
