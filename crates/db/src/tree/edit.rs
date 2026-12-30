//! Changing what a page is called, also by other names, and its icon.

use zettel_api::{
    AccessLevel, ApiErrorCode, ChangedPage, IconOrNone, OtherName, PageEdit, PageId, PageTitle,
    PageWas, TitleEdit,
};

use super::LivePage;
use super::announce::announce_changed;
use super::read::read_page;
use crate::codec::decode;
use crate::editor::edited_by_caller;
use crate::tenancy::note_old_page;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Refusal, Scope};

/// All that a change says, in one statement: so it is made as a whole or not at all, and what was there before is what
/// it replaced. `NULL` in `$3`, `$5` and `$6` leaves a title, an icon and the other names as they are, and an icon of
/// `''` is none. It answers with what is another one now, as it was.
///
/// `updated_at` says when the title or the text was last edited. Search and the date that people see rest
/// on it, so the title that is there already leaves it alone, and an icon and other names always do. Search is told of
/// those by its trigger.
///
/// Changes no row if the page has a title that is not in `$4`. To ask for the title it has is no change, and so
/// always fine.
const EDIT: &str = "UPDATE pages
    SET title = coalesce($3, title),
        icon = CASE WHEN $5::text IS NULL THEN icon ELSE nullif($5, '') END,
        other_names = coalesce($6, other_names),
        updated_at = CASE WHEN title = coalesce($3, title) THEN updated_at ELSE now() END
  WHERE workspace_id = $1 AND id = $2
    AND ($4::text[] IS NULL OR title = ANY($4) OR title = $3)
  RETURNING CASE WHEN old.title <> new.title THEN old.title END,
            CASE WHEN old.icon IS DISTINCT FROM new.icon THEN coalesce(old.icon, '') END,
            CASE WHEN old.other_names <> new.other_names THEN old.other_names END";

impl Refusal {
    /// For a new title in the place of one that the caller did not expect. It does not say which: they may
    /// have lost access since, and reading the page asks for that.
    pub(crate) const TITLE_CHANGED: Self = Self::new(
        ApiErrorCode::TitleChanged,
        "the page has another title by now",
    );
}

/// Stores the change, and says what it made another one. The last one wins, but for a title that says which ones it may
/// replace.
pub(super) async fn store(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    edit: &PageEdit,
) -> Result<PageWas, DbError> {
    page.belongs_to(tx)?;
    let title = edit.title();
    let expected = title.and_then(|TitleEdit { expected, .. }| expected.as_ref());
    let expected = expected.map(|known| {
        let known = known.as_slice().iter().map(PageTitle::as_str);
        known.collect::<Vec<_>>()
    });
    let names = edit.other_names().map(|names| {
        let names = names.iter().map(OtherName::as_str);
        names.collect::<Vec<_>>()
    });
    let was: Option<(Option<String>, Option<String>, Option<Vec<String>>)> = sqlx::query_as(EDIT)
        .bind(tx.scope().workspace_id().0)
        .bind(page.page_id().0)
        .bind(title.map(|TitleEdit { title, .. }| title.as_str()))
        .bind(expected)
        .bind(edit.icon().map(IconOrNone::as_str))
        .bind(names)
        .fetch_optional(tx.conn())
        .await?;
    // The page itself is there: it was read under the lock.
    let (title, icon, other_names) = was.ok_or(Refusal::TITLE_CHANGED)?;
    let was = page_was(title, icon, other_names)?;
    if was.title.is_some() {
        edited_by_caller(tx, &[page.page_id()]).await?;
    }
    announce_changed(tx, [(page.page_id(), page.list().effective())]);
    Ok(was)
}

/// What a page was called, from three columns of which each is `NULL` for what was not changed.
pub(crate) fn page_was(
    title: Option<String>,
    icon: Option<String>,
    other_names: Option<Vec<String>>,
) -> Result<PageWas, DbError> {
    let names = other_names.map(|names| names.into_iter().map(decode).collect());
    Ok(PageWas {
        title: title.map(decode).transpose()?,
        icon: icon.map(decode).transpose()?,
        other_names: names.transpose()?,
    })
}

impl Db {
    /// Changes the title, the icon or the other names of a page, or several of them: all that the change says, or
    /// nothing.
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
    ) -> Result<ChangedPage, DbError> {
        retry(|| self.edit_page_once(scope, page, edit)).await
    }

    async fn edit_page_once(
        &self,
        scope: &Scope,
        page: PageId,
        edit: &PageEdit,
    ) -> Result<ChangedPage, DbError> {
        let mut tx = self.write_in(scope).await?;
        let live = tx.live_page(page, AccessLevel::Edit).await?;
        let was = store(&mut tx, &live, edit).await?;
        note_old_page(&mut tx, &was).await?;
        let edited = read_page(tx.conn(), scope, page).await?;
        tx.commit().await?;
        Ok(ChangedPage::new(edited, was))
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Context as _, Result};
    use tokio::task::JoinSet;
    use zettel_api::KnownTitles;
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
            let known = KnownTitles::try_from(vec![title(known)?])?;
            anyhow::Ok(PageEdit::of_title(title(new)?, Some(known)))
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
