//! Changing what a page is called, also by other names, and its icon.

use zettel_api::{
    AccessLevel, ApiErrorCode, Icon, KnownTitles, OtherName, Page, PageEdit, PageId, PageTitle,
};

use super::LivePage;
use super::announce::announce_changed;
use super::read::read_page;
use crate::editor::{EditedBy, token_name};
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Refusal, Scope};

/// `updated_at` says when the title or the text was last edited, and beside it is who has done that. Search and the
/// date that people see rest on it, so the title that is there already leaves all of it alone.
///
/// Changes no row if the page has a title that is not in `$4`. To ask for the title it has is no change, and so
/// always fine.
const SET_TITLE: &str = concat!(
    "UPDATE pages
    SET title = $3, updated_at = CASE WHEN title = $3 THEN updated_at ELSE now() END,
        edited_by = CASE WHEN title = $3 THEN edited_by ELSE $5 END,
        edited_via = CASE WHEN title = $3 THEN edited_via ELSE $6 END,
        edited_token = CASE WHEN title = $3 THEN edited_token ELSE ",
    token_name!("$7"),
    " END
  WHERE workspace_id = $1 AND id = $2
    AND ($4::text[] IS NULL OR title = ANY($4) OR title = $3)"
);

const SET_ICON: &str = "UPDATE pages SET icon = $3 WHERE workspace_id = $1 AND id = $2";

/// It is no edit of the page, so the date of the last one stays. Search is told by its trigger.
const SET_OTHER_NAMES: &str =
    "UPDATE pages SET other_names = $3 WHERE workspace_id = $1 AND id = $2";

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
        PageEdit::SetOtherNames { names } => set_other_names(tx, page, names).await?,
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
    let (author, via, token) = EditedBy::Caller.values(tx.scope());
    let stored = sqlx::query(SET_TITLE)
        .bind(tx.scope().workspace_id().0)
        .bind(page.page_id().0)
        .bind(title.as_str())
        .bind(expected)
        .bind(author)
        .bind(via)
        .bind(token)
        .execute(tx.conn())
        .await?;
    // The page itself is there: it was read under the lock.
    if stored.rows_affected() == 0 {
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

async fn set_other_names(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    names: &[OtherName],
) -> Result<(), DbError> {
    let names: Vec<&str> = names.iter().map(OtherName::as_str).collect();
    sqlx::query(SET_OTHER_NAMES)
        .bind(tx.scope().workspace_id().0)
        .bind(page.page_id().0)
        .bind(names)
        .execute(tx.conn())
        .await?;
    Ok(())
}

impl Db {
    /// Changes the title, the icon or the other names of a page.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `edit`. `title_changed` if the page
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
        store(&mut tx, &live, edit).await?;
        let edited = read_page(tx.conn(), scope, page).await?;
        tx.commit().await?;
        Ok(edited)
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Context as _, Result};
    use tokio::task::JoinSet;
    use zettel_test_support::fixtures::PageWorld;

    use super::*;
    use crate::write::tests::{code, scope, world};

    /// The older request arrives while the newer one is being stored, and waits. What it compares with is the
    /// title after that, and not the one that was there when it arrived.
    #[tokio::test]
    async fn a_title_is_compared_with_the_one_after_the_wait() -> Result<()> {
        let (test_db, world, db) = world().await?;
        let page = PageWorld::create(&test_db, &world.a).await?.child;
        let member = scope(&db, &world.a.member, world.a.id).await?;
        let title = |text: &str| PageTitle::try_from(text.to_owned());
        let change = |new: &str, known: &str| {
            anyhow::Ok(PageEdit::SetTitle {
                title: title(new)?,
                expected: Some(KnownTitles::try_from(vec![title(known)?])?),
            })
        };
        // Another server, so that only the row in Postgres makes it wait.
        let elsewhere = Db::from_pool(test_db.pool().clone());
        let mut newer = elsewhere.write_in(&member).await?;
        let live = newer.live_page(page, AccessLevel::Edit).await?;
        store(&mut newer, &live, &change("Fish", "Budget")?).await?;
        let mut older = JoinSet::new();
        older.spawn({
            let edit = change("Fi", "Budget")?;
            async move { db.edit_page(&member, page, &edit).await }
        });
        test_db.until_waiting(1).await?;
        assert!(older.try_join_next().is_none(), "it did not wait");
        newer.commit().await?;
        let refused = older.join_next().await.context("no task")??;
        let refused = refused.err().context("it is stored")?;
        assert_eq!(code(&refused), Some(ApiErrorCode::TitleChanged));
        test_db.close().await
    }
}
