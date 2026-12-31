//! Changing what a page is called, also by other names, and its icon.

use sqlx::FromRow;
use zettel_api::{
    AccessLevel, ApiErrorCode, ChangedPage, Icon, IconOrNone, KnownTitles, OtherName, PageEdit,
    PageId, PageSwap, PageTitle, PageWas, Replacement, Swap,
};

use super::LivePage;
use super::announce::announce_changed;
use super::read::read_page;
use crate::codec::decode;
use crate::editor::{EditedBy, token_name};
use crate::tenancy::note_swap;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Refusal, Scope};

/// Nobody else changes it before the end of the transaction, which has the lock of the workspace.
const NOW: &str = "SELECT title, icon, other_names FROM pages WHERE workspace_id = $1 AND id = $2";

/// All that a change says, in one statement.
///
/// `updated_at` says when the title or the text was last edited, and beside it is who has done that. Search and the
/// date that people see rest on it, so the title that is there already leaves all of it alone, and an icon and other
/// names always do. Search is told of those by its trigger.
const EDIT: &str = concat!(
    "UPDATE pages
    SET title = $3, icon = $4, other_names = $5,
        updated_at = CASE WHEN title = $3 THEN updated_at ELSE now() END,
        edited_by = CASE WHEN title = $3 THEN edited_by ELSE $6 END,
        edited_via = CASE WHEN title = $3 THEN edited_via ELSE $7 END,
        edited_token = CASE WHEN title = $3 THEN edited_token ELSE ",
    token_name!("$8"),
    " END
  WHERE workspace_id = $1 AND id = $2"
);

impl Refusal {
    /// For a new title in the place of one that the caller did not expect. It does not say which: they may
    /// have lost access since, and reading the page asks for that.
    pub(crate) const TITLE_CHANGED: Self = Self::new(
        ApiErrorCode::TitleChanged,
        "the page has another title by now",
    );

    /// The same for an icon and for other names.
    const ICON_CHANGED: Self = Self::new(
        ApiErrorCode::ValueChanged,
        "the page has another icon by now",
    );
    const NAMES_CHANGED: Self = Self::new(
        ApiErrorCode::ValueChanged,
        "the page has other names by now that this would replace",
    );
}

#[derive(FromRow)]
struct CalledRow {
    title: String,
    icon: Option<String>,
    other_names: Vec<String>,
}

/// What there is after a change of `was`: the new one, or the same. `expects` says whether a `Known` has it. To ask for
/// what is there already is no change, and so always fine. The last change wins, unless it says what it may replace.
fn after<T: Clone + PartialEq, Known>(
    was: &T,
    change: Option<&Replacement<T, Known>>,
    expects: impl Fn(&Known, &T) -> bool,
    refusal: Refusal,
) -> Result<T, DbError> {
    let Some(Replacement { new, expected }) = change else {
        return Ok(was.clone());
    };
    let may_go = |known| expects(known, was);
    if new == was || expected.as_ref().is_none_or(may_go) {
        Ok(new.clone())
    } else {
        Err(refusal.into())
    }
}

/// Stores the change, and says what it made another one. All that it says is changed, or nothing is.
pub(super) async fn store(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    edit: &PageEdit,
) -> Result<PageSwap, DbError> {
    page.belongs_to(tx)?;
    let ids = (tx.scope().workspace_id().0, page.page_id().0);
    let now = sqlx::query_as(NOW).bind(ids.0).bind(ids.1);
    let CalledRow {
        title,
        icon,
        other_names,
    } = now.fetch_one(tx.conn()).await?;
    let title: PageTitle = decode(title)?;
    let icon = IconOrNone::from(icon.map(decode).transpose()?);
    let names = other_names.into_iter().map(decode);
    let names: Vec<OtherName> = names.collect::<Result<_, _>>()?;

    let is_known = |known: &KnownTitles, title: &PageTitle| known.as_slice().contains(title);
    let new_title = after(&title, edit.title(), is_known, Refusal::TITLE_CHANGED)?;
    let new_icon = after(&icon, edit.icon(), PartialEq::eq, Refusal::ICON_CHANGED)?;
    let new_names = edit.other_names();
    let new_names = after(&names, new_names, PartialEq::eq, Refusal::NAMES_CHANGED)?;
    let (author, via, token) = EditedBy::Caller.values(tx.scope());
    sqlx::query(EDIT)
        .bind(ids.0)
        .bind(ids.1)
        .bind(new_title.as_str())
        .bind(new_icon.icon().map(Icon::as_str))
        .bind(texts(&new_names))
        .bind(author)
        .bind(via)
        .bind(token)
        .execute(tx.conn())
        .await?;
    let swap = PageSwap {
        title: Swap::between(title, new_title),
        icon: Swap::between(icon, new_icon),
        other_names: Swap::between(names, new_names),
    };
    announce_changed(tx, [(page.page_id(), page.list().effective())]);
    Ok(swap)
}

/// Other names as they are stored.
pub(crate) fn texts(names: &[OtherName]) -> Vec<&str> {
    names.iter().map(OtherName::as_str).collect()
}

impl Db {
    /// Changes the title, the icon or the other names of a page, or several of them: all that the change says, or
    /// nothing.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `edit`. `title_changed` if the page
    /// has a title that the change did not expect, and `value_changed` for its icon or its other names. Otherwise
    /// fails if a query fails.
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
        let swap = store(&mut tx, &live, edit).await?;
        note_swap(&mut tx, &swap).await?;
        let edited = read_page(tx.conn(), scope, page).await?;
        tx.commit().await?;
        Ok(ChangedPage::new(edited, PageWas::of(swap)))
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
