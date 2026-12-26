//! Changing what a page is called and its icon.

use zettel_api::{AccessLevel, ApiErrorCode, Icon, KnownTitles, Page, PageEdit, PageId, PageTitle};

use super::LivePage;
use super::announce::announce_changed;
use super::read::read_page;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Refusal, Scope};

/// `updated_at` says when the title or the text was last edited. Search and the date that people see rest
/// on it, so the title that is there already leaves it alone.
///
/// Changes no row if the page has a title that is not in `$4`. To ask for the title it has is no change, and so
/// always fine.
const SET_TITLE: &str = "UPDATE pages
    SET title = $3, updated_at = CASE WHEN title = $3 THEN updated_at ELSE now() END
  WHERE workspace_id = $1 AND id = $2
    AND ($4::text[] IS NULL OR title = ANY($4) OR title = $3)";

const SET_ICON: &str = "UPDATE pages SET icon = $3 WHERE workspace_id = $1 AND id = $2";

impl Refusal {
    /// For a new title in the place of one that the caller did not expect. It does not say which: they may
    /// have lost access since, and reading the page asks for that.
    pub(crate) const TITLE_CHANGED: Self = Self::new(
        ApiErrorCode::TitleChanged,
        "the page has another title by now",
    );
}

/// Stores the change. The last one wins, but for a title that says which ones it may replace.
pub(super) async fn store(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    edit: &PageEdit,
) -> Result<(), DbError> {
    page.belongs_to(tx)?;
    match edit {
        PageEdit::SetTitle { title, expected } => {
            set_title(tx, page, title, expected.as_ref()).await?;
        }
        PageEdit::SetIcon { icon } => set_icon(tx, page, Some(icon)).await?,
        PageEdit::ClearIcon => set_icon(tx, page, None).await?,
    }
    let changed = (page.page_id(), page.list().effective());
    announce_changed(tx, [changed]);
    Ok(())
}

async fn set_title(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    title: &PageTitle,
    expected: Option<&KnownTitles>,
) -> Result<(), DbError> {
    let expected = expected.map(|known| {
        let known = known.as_slice().iter().map(PageTitle::as_str);
        known.collect::<Vec<_>>()
    });
    let changed = sqlx::query(SET_TITLE)
        .bind(tx.scope().workspace_id().0)
        .bind(page.page_id().0)
        .bind(title.as_str())
        .bind(expected)
        .execute(tx.conn())
        .await?;
    // The page itself is there: it was read under the lock.
    if changed.rows_affected() == 0 {
        return Err(Refusal::TITLE_CHANGED.into());
    }
    Ok(())
}

async fn set_icon(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    icon: Option<&Icon>,
) -> Result<(), DbError> {
    sqlx::query(SET_ICON)
        .bind(tx.scope().workspace_id().0)
        .bind(page.page_id().0)
        .bind(icon.map(Icon::as_str))
        .execute(tx.conn())
        .await?;
    Ok(())
}

impl Db {
    /// Changes the title or the icon of a page.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `edit`. [`Refusal::TITLE_CHANGED`] if the page
    /// has a title that the change did not expect. Otherwise fails if a query fails.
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
