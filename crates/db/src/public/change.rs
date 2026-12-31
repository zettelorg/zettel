//! Changing a public link, and answering for one that somebody else kept.
//!
//! A change has only what somebody has changed, and says what it may replace. So whatever somebody else has decided about
//! the same link meanwhile stays, or the change is refused.

use sqlx::types::time::OffsetDateTime;
use zettel_api::{
    ApiErrorCode, ChangedPublicLink, PageId, PublicLink, PublicLinkEdit, PublicLinkField,
    PublicLinkId, PublicLinkSettings,
};

use super::manage::{good_links, links_of, managing, one_of};
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Refusal, Scope, WorkspaceAudit};

/// For a change that would replace what somebody else has decided meanwhile.
const fn changed_meanwhile(field: PublicLinkField) -> Refusal {
    let (field, message) = match field {
        PublicLinkField::Name => ("name", "the link has another name by now"),
        PublicLinkField::Shows => ("shows", "the link shows something else by now"),
        PublicLinkField::EndsAt => ("ends_at", "the link ends at another time by now"),
    };
    Refusal::new(ApiErrorCode::ValueChanged, message).in_field(field)
}

/// Stores what is decided about a link from now on.
async fn store(
    tx: &mut WorkspaceTx,
    (page, link): (PageId, PublicLinkId),
    settings: &PublicLinkSettings,
) -> Result<(), DbError> {
    sqlx::query(
        "UPDATE public_links SET name = $4, shows = $5, ends_at = $6
          WHERE workspace_id = $1 AND page_id = $2 AND id = $3",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(page.0)
    .bind(link.0)
    .bind(settings.name.as_ref().map(|name| name.as_str().to_owned()))
    .bind(settings.shows.as_str())
    .bind(settings.ends_at.map(OffsetDateTime::from))
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Puts a link of `page` into the hands of the caller, and writes down who kept it until now. **The one way in which a
/// link gets another keeper.** Nothing for a link that they keep already.
pub(super) async fn take_in_hand(
    tx: &mut WorkspaceTx,
    page: PageId,
    was: &PublicLink,
) -> Result<(), DbError> {
    let scope = tx.scope();
    let (workspace, user) = (scope.workspace_id(), scope.user_id());
    if was.kept_by.user_id == user {
        return Ok(());
    }
    sqlx::query(
        "UPDATE public_links SET kept_by = $4 WHERE workspace_id = $1 AND page_id = $2 AND id = $3",
    )
    .bind(workspace.0)
    .bind(page.0)
    .bind(was.id.0)
    .bind(user.0)
    .execute(tx.conn())
    .await?;
    tx.audit(&WorkspaceAudit::PublicLinkTaken {
        page,
        link: was.id,
        from: &was.kept_by.display_name,
    })
    .await
}

impl Db {
    /// Changes the name of a public link, what it shows or when it ends: what the change says, and nothing else. The
    /// caller keeps it from now on, also if nothing else changes. Its address stays.
    ///
    /// # Errors
    ///
    /// As for [`Db::create_public_link`], but for the number of links, and `not_found` if the page has no such
    /// link. `value_changed` if something of it is not what the change expects. Otherwise fails if a query fails.
    pub async fn change_public_link(
        &self,
        scope: &Scope,
        (page, link): (PageId, PublicLinkId),
        edit: &PublicLinkEdit,
    ) -> Result<ChangedPublicLink, DbError> {
        self.end_dead_links_of(scope.workspace_id()).await;
        let changed = retry(|| self.change_public_link_once(scope, (page, link), edit)).await;
        self.link_ends.look();
        changed
    }

    async fn change_public_link_once(
        &self,
        scope: &Scope,
        (page, link): (PageId, PublicLinkId),
        edit: &PublicLinkEdit,
    ) -> Result<ChangedPublicLink, DbError> {
        let mut tx = managing(self, scope, page).await?;
        let before = good_links(&mut tx, page).await?;
        let was = one_of(&before, link)?;
        let settings = edit.after(&was.settings).map_err(changed_meanwhile)?;
        take_in_hand(&mut tx, page, was).await?;
        if settings != was.settings {
            store(&mut tx, (page, link), &settings).await?;
            let settings = &settings;
            tx.audit(&WorkspaceAudit::PublicLinkChanged { page, settings })
                .await?;
        }
        // What this link showed or shows, the most of the two, whenever the two differ. That is read of its own
        // row under the lock, and never of the other links of the page: one of them may be ending at this
        // moment (`marks.rs`).
        let (showed, shows) = (was.settings.shows, settings.shows);
        if showed != shows {
            tx.tell_marks(&[(page, showed.max(shows))]).await?;
        }
        let now = links_of(&mut tx, page).await?;
        let changed = ChangedPublicLink::new(one_of(&now, link)?.clone(), &was.settings);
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
        let before = good_links(&mut tx, page).await?;
        take_in_hand(&mut tx, page, one_of(&before, link)?).await?;
        let kept = one_of(&links_of(&mut tx, page).await?, link)?.clone();
        tx.commit().await?;
        Ok(kept)
    }
}
