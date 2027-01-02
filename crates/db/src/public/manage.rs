//! Making, changing and ending the public links of a page, for whoever has full access to it.

use uuid::Uuid;
use zettel_api::{
    AccessLevel, ApiErrorCode, Made, PageId, PublicLink, PublicLinkId, PublicLinkSettings,
    WorkspaceRole,
};

use super::address::{self, NO_LINK, NewAddress};
use super::change::take_in_hand;
use super::ends::{end_dead_links, log_ends};
use super::not_over;
use super::overview::{LinkRow, link_columns, link_people};
use super::switch::require_on;
use crate::audit::LinkEnd;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Refusal, Scope, WorkspaceAudit};

/// **What it takes on a page** to make a link for it, to change one, and to see an address again. An admin of the workspace needs
/// it like everybody, but for ending a link ([`Db::end_public_link`]).
pub(super) const MANAGING: AccessLevel = AccessLevel::Full;

/// Whether somebody who may do this much with a page may end its links.
pub(super) fn manages(level: AccessLevel) -> bool {
    level >= MANAGING
}

/// The number in it is [`PublicLinkSettings::MAX_PER_PAGE`], which a test compares.
const TOO_MANY: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "a page has at most 20 public links: end one that is not needed any more",
);

/// The links of a page that have not ended, the newest first. Whoever changes a link would otherwise bring back
/// one that nobody answers for any more, or count it. Such a one has gone before, in a transaction of its own,
/// because what is refused here is undone. This is for one that has ended since.
pub(super) async fn good_links(
    tx: &mut WorkspaceTx,
    page: PageId,
) -> Result<Vec<PublicLink>, DbError> {
    let workspace = tx.scope().workspace_id();
    let ended = end_dead_links(tx.conn(), workspace).await?;
    for entry in &ended.log {
        tx.audit(entry).await?;
    }
    ended
        .signals
        .into_iter()
        .for_each(|signal| tx.signal(signal));
    links_of(tx, page).await
}

pub(super) async fn links_of(
    tx: &mut WorkspaceTx,
    page: PageId,
) -> Result<Vec<PublicLink>, DbError> {
    let rows: Vec<LinkRow> = sqlx::query_as(concat!(
        "SELECT ",
        link_columns!(),
        " FROM public_links l ",
        link_people!(),
        "WHERE l.workspace_id = $1 AND l.page_id = $2 AND ",
        not_over!("l"),
        " ORDER BY l.id DESC"
    ))
    .bind(tx.scope().workspace_id().0)
    .bind(page.0)
    .fetch_all(tx.conn())
    .await?;
    let links = rows.into_iter().map(LinkRow::read);
    links.collect()
}

/// One link of those, or [`NO_LINK`].
pub(super) fn one_of(links: &[PublicLink], link: PublicLinkId) -> Result<&PublicLink, Refusal> {
    links.iter().find(|it| it.id == link).ok_or(NO_LINK)
}

/// Which links of a page somebody ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinksOfPage {
    One(PublicLinkId),
    All,
}

/// A transaction for somebody who may manage the links of `page`: a person at a browser with full access to it,
/// as it is under the lock of the workspace. **Every change to a link begins here.**
pub(super) async fn managing(db: &Db, scope: &Scope, page: PageId) -> Result<WorkspaceTx, DbError> {
    scope.require_person()?;
    let mut tx = db.write_in(scope).await?;
    tx.live_page(page, MANAGING).await?;
    Ok(tx)
}

impl Db {
    /// Ends one public link of the workspace, for an admin, whatever they may do with its page. They are told nothing about that.
    /// Does nothing if there is no such link.
    ///
    /// # Errors
    ///
    /// `forbidden` below admin. Refuses whoever is no person at a browser. Otherwise fails if a query fails.
    pub async fn end_public_link(&self, scope: &Scope, link: PublicLinkId) -> Result<(), DbError> {
        retry(|| self.end_public_link_once(scope, link)).await
    }

    async fn end_public_link_once(&self, scope: &Scope, link: PublicLinkId) -> Result<(), DbError> {
        scope.require_person()?;
        let mut tx = self.write_in(scope).await?;
        tx.require(WorkspaceRole::Admin)?;
        let ended: Vec<(Uuid, String)> = sqlx::query_as(
            "DELETE FROM public_links WHERE workspace_id = $1 AND id = $2 RETURNING page_id, shows",
        )
        .bind(scope.workspace_id().0)
        .bind(link.0)
        .fetch_all(tx.conn())
        .await?;
        log_ends(&mut tx, ended, LinkEnd::Withdrawn).await?;
        tx.commit().await
    }

    /// Makes a public link for a page, with the id and the address of `address`. The caller keeps it.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_PAGE`], [`Refusal::LEVEL_TOO_LOW`] below full access, and [`Refusal::PAGE_TRASHED`].
    /// [`Refusal::PUBLIC_LINKS_OFF`] if the workspace has none, and `conflict` if the page has as many as it
    /// may have. Refuses whoever is no person at a browser. Otherwise fails if a query fails.
    pub async fn create_public_link(
        &self,
        scope: &Scope,
        page: PageId,
        settings: &PublicLinkSettings,
        address: &NewAddress,
    ) -> Result<PublicLink, DbError> {
        self.end_dead_links_of(scope.workspace_id()).await;
        let made = retry(|| self.create_public_link_once(scope, page, settings, address)).await;
        self.link_ends.look();
        made
    }

    async fn create_public_link_once(
        &self,
        scope: &Scope,
        page: PageId,
        settings: &PublicLinkSettings,
        address: &NewAddress,
    ) -> Result<PublicLink, DbError> {
        let mut tx = managing(self, scope, page).await?;
        require_on(&mut tx).await?;
        let before = good_links(&mut tx, page).await?;
        // Nobody makes another one meanwhile: all of them wait for the lock of the workspace.
        if before.len() >= PublicLinkSettings::MAX_PER_PAGE {
            return Err(TOO_MANY.into());
        }
        let id = address.link();
        address::insert(&mut tx, page, settings, address).await?;
        tx.audit(&WorkspaceAudit::PublicLinkCreated { page, settings })
            .await?;
        let now = links_of(&mut tx, page).await?;
        // Always, also beside a link that shows the same: that one may be ending at this moment (`marks.rs`).
        tx.tell_marks(&[(page, settings.shows)]).await?;
        tx.tell_made(Made::PublicLink { public_link_id: id });
        let made = one_of(&now, id)?.clone();
        tx.commit().await?;
        Ok(made)
    }

    /// Gives the public link that `address` was made for another address: that one. The one before stops
    /// working. The caller keeps the link from now on.
    ///
    /// # Errors
    ///
    /// As for [`Db::change_public_link`].
    pub async fn renew_public_link(
        &self,
        scope: &Scope,
        page: PageId,
        address: &NewAddress,
    ) -> Result<PublicLink, DbError> {
        self.end_dead_links_of(scope.workspace_id()).await;
        retry(|| self.renew_public_link_once(scope, page, address)).await
    }

    async fn renew_public_link_once(
        &self,
        scope: &Scope,
        page: PageId,
        address: &NewAddress,
    ) -> Result<PublicLink, DbError> {
        let mut tx = managing(self, scope, page).await?;
        let link = address.link();
        let before = good_links(&mut tx, page).await?;
        address::replace(&mut tx, page, address).await?;
        take_in_hand(&mut tx, page, one_of(&before, link)?).await?;
        tx.audit(&WorkspaceAudit::PublicLinkRenewed { page, link })
            .await?;
        let renewed = one_of(&links_of(&mut tx, page).await?, link)?.clone();
        tx.commit().await?;
        Ok(renewed)
    }

    /// Ends one public link of a page, or all of them. Does nothing if there is none.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_PAGE`], [`Refusal::LEVEL_TOO_LOW`] below full access, and [`Refusal::PAGE_TRASHED`],
    /// though a page in the trash has none. Refuses whoever is no person at a browser. Otherwise fails if a
    /// query fails.
    pub async fn revoke_public_links(
        &self,
        scope: &Scope,
        page: PageId,
        which: LinksOfPage,
    ) -> Result<(), DbError> {
        retry(|| self.revoke_public_links_once(scope, page, which)).await
    }

    async fn revoke_public_links_once(
        &self,
        scope: &Scope,
        page: PageId,
        which: LinksOfPage,
    ) -> Result<(), DbError> {
        let mut tx = managing(self, scope, page).await?;
        let only = match which {
            LinksOfPage::One(link) => Some(link.0),
            LinksOfPage::All => None,
        };
        let ended: Vec<(Uuid, String)> = sqlx::query_as(
            "DELETE FROM public_links
              WHERE workspace_id = $1 AND page_id = $2 AND ($3::uuid IS NULL OR id = $3)
          RETURNING page_id, shows",
        )
        .bind(scope.workspace_id().0)
        .bind(page.0)
        .bind(only)
        .fetch_all(tx.conn())
        .await?;
        log_ends(&mut tx, ended, LinkEnd::Withdrawn).await?;
        tx.commit().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_refusal_names_the_limit() {
        let limit = PublicLinkSettings::MAX_PER_PAGE.to_string();
        assert!(
            TOO_MANY
                .message
                .contains(&format!("at most {limit} public"))
        );
    }

    #[test]
    fn only_full_access_manages_links() {
        use AccessLevel::{Comment, Edit, Full, View};
        assert_eq!(
            [View, Comment, Edit, Full].map(manages),
            [false, false, false, true]
        );
    }
}
