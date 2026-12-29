//! Making, changing and ending the public links of a page, for whoever has full access to it.

use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    AccessLevel, ApiErrorCode, Made, PageId, PublicLink, PublicLinkId, PublicLinkSettings,
};

use super::address::{self, AddressKeeping, NO_LINK, NewAddress};
use super::ends::{end_dead_links, log_ends};
use super::not_over;
use super::overview::{LinkRow, link_columns, link_people};
use super::switch::require_on;
use crate::audit::LinkEnd;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Refusal, Scope, WorkspaceAudit};

/// **What it takes on a page** to make a link for it, to change or end one, and to see an address again. An
/// admin of the workspace needs it like everybody.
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
    addresses: AddressKeeping,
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
    links_of(tx, page, addresses).await
}

async fn links_of(
    tx: &mut WorkspaceTx,
    page: PageId,
    addresses: AddressKeeping,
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
    let links = rows.into_iter().map(|row| row.read(addresses));
    links.collect()
}

/// One link of those, or [`NO_LINK`].
fn one_of(links: &[PublicLink], link: PublicLinkId) -> Result<&PublicLink, Refusal> {
    links.iter().find(|it| it.id == link).ok_or(NO_LINK)
}

/// Which links of a page somebody ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinksOfPage {
    One(PublicLinkId),
    All,
}

/// Stores what somebody has decided about a link, and puts it into their hands.
async fn take_over(
    tx: &mut WorkspaceTx,
    (page, link): (PageId, PublicLinkId),
    settings: &PublicLinkSettings,
) -> Result<(), DbError> {
    sqlx::query(
        "UPDATE public_links SET name = $4, shows = $5, ends_at = $6, kept_by = $7
          WHERE workspace_id = $1 AND page_id = $2 AND id = $3",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(page.0)
    .bind(link.0)
    .bind(settings.name.as_ref().map(|name| name.as_str().to_owned()))
    .bind(settings.shows.as_str())
    .bind(settings.ends_at.map(OffsetDateTime::from))
    .bind(tx.scope().user_id().0)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// A transaction for somebody who may manage the links of `page`: a person at a browser with full access to it,
/// as it is under the lock of the workspace. **Every change to a link begins here.**
async fn managing(db: &Db, scope: &Scope, page: PageId) -> Result<WorkspaceTx, DbError> {
    scope.require_person()?;
    let mut tx = db.write_in(scope).await?;
    tx.live_page(page, MANAGING).await?;
    Ok(tx)
}

impl Db {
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
        retry(|| self.create_public_link_once(scope, page, settings, address)).await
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
        let before = good_links(&mut tx, page, self.addresses).await?;
        // Nobody makes another one meanwhile: all of them wait for the lock of the workspace.
        if before.len() >= PublicLinkSettings::MAX_PER_PAGE {
            return Err(TOO_MANY.into());
        }
        let id = address.link();
        address::insert(&mut tx, page, settings, address).await?;
        tx.audit(&WorkspaceAudit::PublicLinkCreated { page, settings })
            .await?;
        let now = links_of(&mut tx, page, self.addresses).await?;
        // Always, also beside a link that shows the same: that one may be ending at this moment (`marks.rs`).
        tx.tell_marks(&[(page, settings.shows)]).await?;
        tx.tell_made(Made::PublicLink { public_link_id: id });
        let made = one_of(&now, id)?.clone();
        tx.commit().await?;
        Ok(made)
    }

    /// Changes the name of a public link, what it shows and when it ends. The caller keeps it from now on, also
    /// if nothing else changes. Its address stays.
    ///
    /// # Errors
    ///
    /// As for [`Db::create_public_link`], but for the number of links, and `not_found` if the page has no such
    /// link. Otherwise fails if a query fails.
    pub async fn change_public_link(
        &self,
        scope: &Scope,
        (page, link): (PageId, PublicLinkId),
        settings: &PublicLinkSettings,
    ) -> Result<PublicLink, DbError> {
        self.end_dead_links_of(scope.workspace_id()).await;
        retry(|| self.change_public_link_once(scope, (page, link), settings)).await
    }

    async fn change_public_link_once(
        &self,
        scope: &Scope,
        (page, link): (PageId, PublicLinkId),
        settings: &PublicLinkSettings,
    ) -> Result<PublicLink, DbError> {
        let mut tx = managing(self, scope, page).await?;
        let before = good_links(&mut tx, page, self.addresses).await?;
        let was = one_of(&before, link)?;
        if (&was.settings, was.kept_by.user_id) == (settings, scope.user_id()) {
            let same = was.clone();
            tx.commit().await?;
            return Ok(same);
        }
        // What this link showed or shows, the most of the two, whenever the two differ. That is read of its own
        // row under the lock, and never of the other links of the page: one of them may be ending at this
        // moment (`marks.rs`).
        let (showed, shows) = (was.settings.shows, settings.shows);
        take_over(&mut tx, (page, link), settings).await?;
        tx.audit(&WorkspaceAudit::PublicLinkChanged { page, settings })
            .await?;
        if showed != shows {
            tx.tell_marks(&[(page, showed.max(shows))]).await?;
        }
        let now = links_of(&mut tx, page, self.addresses).await?;
        let changed = one_of(&now, link)?.clone();
        tx.commit().await?;
        Ok(changed)
    }

    /// Puts a public link into the hands of the caller, and changes nothing else about it. It takes no settings:
    /// what the link shows and when it ends stay as they are stored, whatever the caller last saw of them.
    ///
    /// # Errors
    ///
    /// As for [`Db::change_public_link`].
    pub async fn keep_public_link(
        &self,
        scope: &Scope,
        (page, link): (PageId, PublicLinkId),
    ) -> Result<PublicLink, DbError> {
        self.end_dead_links_of(scope.workspace_id()).await;
        retry(|| self.keep_public_link_once(scope, (page, link))).await
    }

    async fn keep_public_link_once(
        &self,
        scope: &Scope,
        (page, link): (PageId, PublicLinkId),
    ) -> Result<PublicLink, DbError> {
        let mut tx = managing(self, scope, page).await?;
        let before = good_links(&mut tx, page, self.addresses).await?;
        let was = one_of(&before, link)?;
        if was.kept_by.user_id == scope.user_id() {
            let same = was.clone();
            tx.commit().await?;
            return Ok(same);
        }
        sqlx::query(
            "UPDATE public_links SET kept_by = $4 WHERE workspace_id = $1 AND page_id = $2 AND id = $3",
        )
        .bind(scope.workspace_id().0)
        .bind(page.0)
        .bind(link.0)
        .bind(scope.user_id().0)
        .execute(tx.conn())
        .await?;
        // The line of a change, with the settings as they are: who answers for the link is what changed.
        let settings = &was.settings;
        tx.audit(&WorkspaceAudit::PublicLinkChanged { page, settings })
            .await?;
        let now = links_of(&mut tx, page, self.addresses).await?;
        let kept = one_of(&now, link)?.clone();
        tx.commit().await?;
        Ok(kept)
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
        one_of(&good_links(&mut tx, page, self.addresses).await?, link)?;
        address::replace(&mut tx, page, address).await?;
        tx.audit(&WorkspaceAudit::PublicLinkRenewed { page, link })
            .await?;
        let renewed = one_of(&links_of(&mut tx, page, self.addresses).await?, link)?.clone();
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
