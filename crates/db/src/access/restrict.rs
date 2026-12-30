//! Letting a page stand alone, and letting it follow what is above it again.

use zettel_api::{
    AccessChanged, AccessLevel, AccessListId, Grantee, PageId, RestrictKeep, SharingMode,
};

use super::grants::{change_mode, commit_access, grant};
use super::{WhoReads, chain_cte};
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Readers, Scope};

/// Puts everybody on `list` who is on `from`, or on one that it adds to, with the highest level they are
/// given there. Whoever is on `list` already with a higher one keeps it.
async fn copy_grants(
    tx: &mut WorkspaceTx,
    from: AccessListId,
    list: AccessListId,
) -> Result<(), DbError> {
    let by = tx.scope().user_id();
    sqlx::query(concat!(
        "WITH RECURSIVE ",
        chain_cte!("$2"),
        " INSERT INTO access_grants (workspace_id, access_list_id, user_id, group_id, level, granted_by)
          SELECT $1, $3, g.user_id, g.group_id, max(g.level), $4
            FROM chain c JOIN access_grants g ON g.workspace_id = $1 AND g.access_list_id = c.id
           GROUP BY g.user_id, g.group_id
          ON CONFLICT (access_list_id, user_id, group_id, workspace_id)
          DO UPDATE SET level = greatest(access_grants.level, EXCLUDED.level)"
    ))
    .bind(tx.scope().workspace_id().0)
    .bind(from.0)
    .bind(list.0)
    .bind(by.0)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Takes everybody off `list`, and ends the open invites to every page that has it: whoever used one would
/// be back on it.
async fn clear(tx: &mut WorkspaceTx, list: AccessListId) -> Result<(), DbError> {
    let workspace = tx.scope().workspace_id();
    sqlx::query("DELETE FROM access_grants WHERE workspace_id = $1 AND access_list_id = $2")
        .bind(workspace.0)
        .bind(list.0)
        .execute(tx.conn())
        .await?;
    sqlx::query(
        "DELETE FROM invites i USING pages p
          WHERE i.workspace_id = $1 AND i.accepted_at IS NULL
            AND p.workspace_id = $1 AND p.id = i.page_id AND p.access_list_id = $2",
    )
    .bind(workspace.0)
    .bind(list.0)
    .execute(tx.conn())
    .await?;
    Ok(())
}

impl Db {
    /// Gives a page a list that stands alone, so that access to what is above it no longer counts. The
    /// caller has full access afterwards, and besides them those that `keep` says. The answer says who can do less.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_PAGE`](crate::Refusal::NO_PAGE),
    /// [`Refusal::LEVEL_TOO_LOW`](crate::Refusal::LEVEL_TOO_LOW) below full access, and
    /// [`Refusal::PAGE_TRASHED`](crate::Refusal::PAGE_TRASHED). Otherwise fails if a query fails.
    pub async fn restrict_page(
        &self,
        scope: &Scope,
        page: PageId,
        keep: RestrictKeep,
    ) -> Result<AccessChanged, DbError> {
        retry(|| self.restrict_page_once(scope, page, keep)).await
    }

    async fn restrict_page_once(
        &self,
        scope: &Scope,
        page: PageId,
        keep: RestrictKeep,
    ) -> Result<AccessChanged, DbError> {
        let mut tx = self.write_in(scope).await?;
        let mut page = tx.live_page(page, AccessLevel::Full).await?;
        let (before, above) = (page.list().effective(), page.list().above());
        let could = WhoReads::on(&mut tx, before).await?;
        change_mode(&mut tx, &mut page, SharingMode::Restricted).await?;
        let own = page.list().effective();
        match (keep, above) {
            (RestrictKeep::OnlyMe, _) => clear(&mut tx, own).await?,
            (RestrictKeep::CurrentPeople, Some(above)) => copy_grants(&mut tx, above, own).await?,
            // It stands alone already, with the people it has.
            (RestrictKeep::CurrentPeople, None) => {}
        }
        let caller = Grantee::User {
            user_id: scope.user_id(),
        };
        grant(&mut tx, own, caller, AccessLevel::Full).await?;
        // The caller is among them. Nobody else is put on the list who could not read it.
        commit_access(tx, own, (could, Readers::Of(vec![before]))).await
    }

    /// Removes a page's own list with everybody on it, so that whoever can open what is above can open the
    /// page. That may leave the caller without access.
    ///
    /// # Errors
    ///
    /// As [`Db::restrict_page`], `last_full_access` if nobody has full access to what is above, and
    /// [`Refusal::WOULD_BE_PUBLIC`](crate::Refusal::WOULD_BE_PUBLIC) if a public link shows the page then and the
    /// caller has not agreed.
    pub async fn inherit_page_access(
        &self,
        scope: &Scope,
        page: PageId,
    ) -> Result<AccessChanged, DbError> {
        retry(|| self.inherit_page_access_once(scope, page)).await
    }

    async fn inherit_page_access_once(
        &self,
        scope: &Scope,
        page: PageId,
    ) -> Result<AccessChanged, DbError> {
        let mut tx = self.write_in(scope).await?;
        let mut page = tx.live_page(page, AccessLevel::Full).await?;
        let before = page.list().effective();
        let could = WhoReads::on(&mut tx, before).await?;
        let shown = tx.publicity(page.page_id()).await?;
        change_mode(&mut tx, &mut page, SharingMode::Inherited).await?;
        tx.agree_to_publish(page.page_id(), shown, page.level())
            .await?;
        let now = page.list().effective();
        commit_access(tx, now, (could, Readers::Of(vec![before, now]))).await
    }
}
