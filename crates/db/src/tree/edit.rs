//! Changing what a page is called and its icon.

use zettel_api::{AccessLevel, Icon, Page, PageEdit, PageId};

use super::LivePage;
use super::announce::announce_changed;
use super::read::read_page;
use crate::stub::not_built;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Scope};

/// `updated_at` says when the title or the text was last edited. Search and the date that people see rest
/// on it, so the title that is there already leaves it alone.
const SET_TITLE: &str = "UPDATE pages
    SET title = $3, updated_at = CASE WHEN title = $3 THEN updated_at ELSE now() END
  WHERE workspace_id = $1 AND id = $2";

const SET_ICON: &str = "UPDATE pages SET icon = $3 WHERE workspace_id = $1 AND id = $2";

/// Stores the change. The last one wins.
pub(super) async fn store(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    edit: &PageEdit,
) -> Result<(), DbError> {
    page.belongs_to(tx)?;
    let (sql, value) = match edit {
        PageEdit::SetTitle { title } => (SET_TITLE, Some(title.as_str())),
        PageEdit::SetIcon { icon } => (SET_ICON, Some(Icon::as_str(icon))),
        PageEdit::ClearIcon => (SET_ICON, None),
        PageEdit::SetOtherNames { .. } => return not_built(),
    };
    sqlx::query(sql)
        .bind(tx.scope().workspace_id().0)
        .bind(page.page_id().0)
        .bind(value)
        .execute(tx.conn())
        .await?;
    let changed = (page.page_id(), page.list().effective());
    announce_changed(tx, [changed]);
    Ok(())
}

impl Db {
    /// Changes the title or the icon of a page.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `edit`. Otherwise fails if a query fails.
    pub async fn edit_page(
        &self,
        scope: &Scope,
        page: PageId,
        edit: &PageEdit,
    ) -> Result<Page, DbError> {
        retry(|| self.edit_page_once(scope, page, edit)).await
    }

    async fn edit_page_once(
        &self,
        scope: &Scope,
        page: PageId,
        edit: &PageEdit,
    ) -> Result<Page, DbError> {
        let mut tx = self.write_in(scope).await?;
        let live = tx.live_page(page, AccessLevel::Edit).await?;
        // With the title that it has had.
        tx.tell_writing(live.space_id(), Some(page)).await?;
        store(&mut tx, &live, edit).await?;
        let edited = read_page(tx.conn(), scope, page).await?;
        tx.commit().await?;
        Ok(edited)
    }
}
