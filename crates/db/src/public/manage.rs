//! Making, changing and ending the public link of a page, for whoever has full access to it.

use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    AccessLevel, ApiErrorCode, Made, PageId, PublicLink, PublicLinkId, PublicLinkSecret,
    PublicLinkSettings, PublicReach,
};

use super::ends::{end_dead_links, log_ends};
use super::overview::{LinkRow, link_columns, link_people};
use super::switch::require_on;
use crate::audit::LinkEnd;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Refusal, Scope, SecretHash, WorkspaceAudit};

const HAS_ONE: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "this page has a public link already",
);

const HAS_NONE: Refusal = Refusal::new(ApiErrorCode::NotFound, "this page has no public link");

/// The link of a page that has not ended. Whoever changes a link would otherwise bring back one that nobody answers for
/// any more. Such a one has gone before, in a transaction of its own, because what is refused here is undone. This is
/// for one that has ended since.
async fn good_link_of(tx: &mut WorkspaceTx, page: PageId) -> Result<Option<PublicLink>, DbError> {
    let workspace = tx.scope().workspace_id();
    let ended = end_dead_links(tx.conn(), workspace).await?;
    for entry in &ended.log {
        tx.audit(entry).await?;
    }
    ended
        .signals
        .into_iter()
        .for_each(|signal| tx.signal(signal));
    link_of(tx, page).await
}

async fn link_of(tx: &mut WorkspaceTx, page: PageId) -> Result<Option<PublicLink>, DbError> {
    let row: Option<LinkRow> = sqlx::query_as(concat!(
        "SELECT ",
        link_columns!(),
        " FROM public_links l ",
        link_people!(),
        "WHERE l.workspace_id = $1 AND l.page_id = $2 AND (l.ends_at IS NULL OR l.ends_at > now())"
    ))
    .bind(tx.scope().workspace_id().0)
    .bind(page.0)
    .fetch_optional(tx.conn())
    .await?;
    row.map(PublicLink::try_from).transpose()
}

/// Takes away the link of a page, if it has one.
async fn end(tx: &mut WorkspaceTx, page: PageId) -> Result<(), DbError> {
    let ended: Vec<(Uuid, String)> = sqlx::query_as(
        "DELETE FROM public_links WHERE workspace_id = $1 AND page_id = $2 RETURNING page_id, shows",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(page.0)
    .fetch_all(tx.conn())
    .await?;
    log_ends(tx, ended, LinkEnd::Withdrawn).await
}

/// Stores something about the link of a page and puts it into the hands of the caller, who has full access. Returns
/// it as it is then.
async fn take_over(
    tx: &mut WorkspaceTx,
    page: PageId,
    settings: PublicLinkSettings,
    secret: Option<&SecretHash<PublicLinkSecret>>,
) -> Result<PublicLink, DbError> {
    sqlx::query(
        "UPDATE public_links
            SET shows = $3, ends_at = $4, kept_by = $5, secret_sha256 = coalesce($6, secret_sha256)
          WHERE workspace_id = $1 AND page_id = $2",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(page.0)
    .bind(settings.shows.as_str())
    .bind(settings.ends_at.map(OffsetDateTime::from))
    .bind(tx.scope().user_id().0)
    .bind(secret.map(|secret| secret.as_bytes().to_vec()))
    .execute(tx.conn())
    .await?;
    link_of(tx, page).await?.ok_or(HAS_NONE.into())
}

impl Db {
    /// Makes a public link for a page. Its address holds the secret behind `secret`. The caller keeps it.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_PAGE`], [`Refusal::LEVEL_TOO_LOW`] below full access, and [`Refusal::PAGE_TRASHED`].
    /// [`Refusal::PUBLIC_LINKS_OFF`] if the workspace has none, and `conflict` if the page has one. Otherwise
    /// fails if a query fails.
    pub async fn create_public_link(
        &self,
        scope: &Scope,
        page: PageId,
        settings: PublicLinkSettings,
        secret: &SecretHash<PublicLinkSecret>,
    ) -> Result<PublicLink, DbError> {
        self.end_dead_links_of(scope.workspace_id()).await;
        retry(|| self.create_public_link_once(scope, page, settings, secret)).await
    }

    async fn create_public_link_once(
        &self,
        scope: &Scope,
        page: PageId,
        settings: PublicLinkSettings,
        secret: &SecretHash<PublicLinkSecret>,
    ) -> Result<PublicLink, DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.live_page(page, AccessLevel::Full).await?;
        require_on(&mut tx).await?;
        if good_link_of(&mut tx, page).await?.is_some() {
            return Err(HAS_ONE.into());
        }
        let id = PublicLinkId::generate();
        sqlx::query(
            "INSERT INTO public_links (workspace_id, id, page_id, secret_sha256, shows, ends_at, made_by, kept_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $7)",
        )
        .bind(scope.workspace_id().0)
        .bind(id.0)
        .bind(page.0)
        .bind(secret.as_bytes())
        .bind(settings.shows.as_str())
        .bind(settings.ends_at.map(OffsetDateTime::from))
        .bind(scope.user_id().0)
        .execute(tx.conn())
        .await?;
        tx.audit(&WorkspaceAudit::PublicLinkCreated { page, settings })
            .await?;
        tx.tell_marks(&[(page, settings.shows)]).await?;
        tx.tell_made(Made::PublicLink { public_link_id: id });
        let made = link_of(&mut tx, page).await?.ok_or(HAS_NONE)?;
        tx.commit().await?;
        Ok(made)
    }

    /// Changes what a public link shows and when it ends. The caller keeps it from now on, also if nothing else
    /// changes. Its address stays.
    ///
    /// # Errors
    ///
    /// As for [`Db::create_public_link`], and `not_found` if the page has no link. Otherwise fails if a query
    /// fails.
    pub async fn change_public_link(
        &self,
        scope: &Scope,
        page: PageId,
        settings: PublicLinkSettings,
    ) -> Result<PublicLink, DbError> {
        self.end_dead_links_of(scope.workspace_id()).await;
        retry(|| self.change_public_link_once(scope, page, settings)).await
    }

    async fn change_public_link_once(
        &self,
        scope: &Scope,
        page: PageId,
        settings: PublicLinkSettings,
    ) -> Result<PublicLink, DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.live_page(page, AccessLevel::Full).await?;
        let link = good_link_of(&mut tx, page).await?.ok_or(HAS_NONE)?;
        let changed = if (link.settings, link.kept_by.user_id) == (settings, scope.user_id()) {
            link
        } else {
            let changed = take_over(&mut tx, page, settings, None).await?;
            tx.audit(&WorkspaceAudit::PublicLinkChanged { page, settings })
                .await?;
            if link.settings.shows != settings.shows {
                // The pages below are public now, or are not any more.
                tx.tell_marks(&[(page, PublicReach::PageAndBelow)]).await?;
            }
            changed
        };
        tx.commit().await?;
        Ok(changed)
    }

    /// Gives a public link another address, which holds the secret behind `secret`. The one before stops
    /// working. The caller keeps the link from now on.
    ///
    /// # Errors
    ///
    /// As for [`Db::change_public_link`].
    pub async fn renew_public_link(
        &self,
        scope: &Scope,
        page: PageId,
        secret: &SecretHash<PublicLinkSecret>,
    ) -> Result<PublicLink, DbError> {
        self.end_dead_links_of(scope.workspace_id()).await;
        retry(|| self.renew_public_link_once(scope, page, secret)).await
    }

    async fn renew_public_link_once(
        &self,
        scope: &Scope,
        page: PageId,
        secret: &SecretHash<PublicLinkSecret>,
    ) -> Result<PublicLink, DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.live_page(page, AccessLevel::Full).await?;
        let link = good_link_of(&mut tx, page).await?.ok_or(HAS_NONE)?;
        let renewed = take_over(&mut tx, page, link.settings, Some(secret)).await?;
        tx.audit(&WorkspaceAudit::PublicLinkRenewed { page })
            .await?;
        tx.commit().await?;
        Ok(renewed)
    }

    /// Ends the public link of a page. Does nothing if it has none.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_PAGE`], [`Refusal::LEVEL_TOO_LOW`] below full access, and [`Refusal::PAGE_TRASHED`],
    /// though a page in the trash has none. Otherwise fails if a query fails.
    pub async fn revoke_public_link(&self, scope: &Scope, page: PageId) -> Result<(), DbError> {
        retry(|| self.revoke_public_link_once(scope, page)).await
    }

    async fn revoke_public_link_once(&self, scope: &Scope, page: PageId) -> Result<(), DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.live_page(page, AccessLevel::Full).await?;
        end(&mut tx, page).await?;
        tx.commit().await
    }
}
