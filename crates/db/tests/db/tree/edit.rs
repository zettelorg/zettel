//! Titles and icons, and the date of the last edit.

use anyhow::{Context as _, Result};
use sqlx::types::time::OffsetDateTime;
use zettel_api::{
    AccessChangeConsent, ApiErrorCode, Icon, MovePage, PageEdit, PageId, PageOrder, PageTitle,
    RestorePage, SubpageCopy,
};

use super::support::{Stage, announced, below, same_list};
use crate::support::refused_as;

fn title(text: &str) -> Result<PageEdit> {
    let title = PageTitle::try_from(text.to_owned())?;
    Ok(PageEdit::SetTitle { title })
}

fn icon(text: &str) -> Result<PageEdit> {
    let icon = Icon::try_from(text.to_owned())?;
    Ok(PageEdit::SetIcon { icon })
}

#[tokio::test]
async fn the_last_edit_wins_and_its_readers_are_told() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let mut signals = stage.db.signals();
    for (edit, title, icon) in [
        (title("Money")?, "Money", None),
        (icon("\u{1f4b0}")?, "Money", Some("\u{1f4b0}")),
        (title("Cash")?, "Cash", Some("\u{1f4b0}")),
        (icon("\u{1f41f}")?, "Cash", Some("\u{1f41f}")),
        (title("")?, "", Some("\u{1f41f}")),
        (PageEdit::ClearIcon, "", None),
    ] {
        let edited = stage.db.edit_page(&stage.member, page, &edit).await?;
        let node = &edited.node;
        let shown = node.icon.as_ref().map(Icon::as_str);
        assert_eq!((node.title.as_str(), shown), (title, icon), "{edit:?}");
        assert_eq!(
            stage.read(&stage.owner, page).await.map(|p| p.node.title),
            Some(edited.node.title)
        );
        let told = same_list(stage.pages.team.list, &[page]);
        assert_eq!(announced(&mut signals)?, [told]);
    }
    stage.close().await
}

#[tokio::test]
async fn only_whoever_may_edit_a_page_edits_it() -> Result<()> {
    let stage = Stage::new().await?;
    let pages = &stage.pages;
    for (who, page, code) in [
        (&stage.guest, pages.extended, ApiErrorCode::Forbidden),
        (&stage.guest, pages.root, ApiErrorCode::NotFound),
        (&stage.owner, pages.restricted, ApiErrorCode::NotFound),
        (&stage.owner, PageId::generate(), ApiErrorCode::NotFound),
        (&stage.member, pages.trashed, ApiErrorCode::PageTrashed),
    ] {
        let edited = stage.db.edit_page(who, page, &title("Mine")?).await;
        assert_eq!(refused_as(edited), Some(code), "{page:?}");
    }
    let titles = "SELECT title FROM pages WHERE title = 'Mine'";
    let changed: Vec<String> = sqlx::query_scalar(titles)
        .fetch_all(stage.test_db.pool())
        .await?;
    assert_eq!(changed, [""; 0]);
    stage.close().await
}

/// When each page was last edited, in order of their ids.
async fn dates(stage: &Stage) -> Result<Vec<(PageId, OffsetDateTime)>> {
    let dates: Vec<(sqlx::types::Uuid, OffsetDateTime)> =
        sqlx::query_as("SELECT id, updated_at FROM pages ORDER BY id")
            .fetch_all(stage.test_db.pool())
            .await?;
    Ok(dates
        .into_iter()
        .map(|(page, at)| (PageId(page), at))
        .collect())
}

/// Search and the date that people see rest on it. Every write to pages is here, and only a new title moves
/// the date of a page that is there.
#[tokio::test]
async fn only_a_new_title_makes_a_page_newer() -> Result<()> {
    let stage = Stage::new().await?;
    let Stage {
        db, owner, pages, ..
    } = &stage;
    let age = "UPDATE pages SET updated_at = now() - interval '1 day', created_at = now() - interval '2 days'";
    sqlx::query(age).execute(stage.test_db.pool()).await?;
    let old = dates(&stage).await?;

    let into = |parent, order| MovePage {
        parent,
        order,
        access_change: AccessChangeConsent::Accept,
    };
    let child = pages.child;
    db.edit_page(owner, child, &title("Budget")?).await?;
    db.edit_page(owner, child, &icon("\u{1f41f}")?).await?;
    db.edit_page(owner, child, &PageEdit::ClearIcon).await?;
    let first = into(below(pages.root), PageOrder::First);
    db.move_page(owner, pages.extended, &first).await?;
    db.move_page(owner, child, &into(pages.empty.top(), PageOrder::Last))
        .await?;
    db.trash_page(owner, child).await?;
    db.restore_page(owner, child, &RestorePage::Original)
        .await?;
    db.trash_page(owner, child).await?;
    let elsewhere = RestorePage::Into {
        parent: below(pages.root),
        access_change: AccessChangeConsent::Accept,
    };
    db.restore_page(owner, child, &elsewhere).await?;
    // Everybody in the place gets a new position.
    let longest = "UPDATE pages SET position = 'a' || repeat('0', 63) || '1' WHERE id = $1";
    let longest = sqlx::query(longest).bind(child.0);
    longest.execute(stage.test_db.pool()).await?;
    let copy = db
        .duplicate_page(owner, pages.root, SubpageCopy::All)
        .await?;
    let page_id = pages.root;
    let made = stage.create(owner, pages.team.top(), PageOrder::After { page_id }, "New");
    let made = made.await?.node;
    // One of the kept pages goes to the top of its space, and the rest is gone.
    db.trash_page(owner, pages.root).await?;
    db.delete_page(owner, pages.root).await?;

    let now = dates(&stage).await?;
    let mut survivors = 0;
    for (page, at) in &old {
        let Some((_, now)) = now.iter().find(|(id, _)| id == page) else {
            continue;
        };
        survivors += 1;
        assert_eq!(now, at, "{page:?}");
    }
    assert!(survivors > 4 && survivors < old.len(), "{survivors} left");
    let copied = &copy.page;
    assert_eq!(copied.node.updated_at, copied.created_at);
    assert!(OffsetDateTime::from(copied.created_at) > old[0].1);

    let edited = db.edit_page(owner, made.id, &title("Newer")?).await?;
    assert!(edited.node.updated_at > made.updated_at);
    let again = db.edit_page(owner, made.id, &title("Newer")?).await?;
    assert_eq!(again.node.updated_at, edited.node.updated_at);
    let created = edited.created_at;
    assert_eq!(
        created,
        stage
            .read(owner, made.id)
            .await
            .context("it is there")?
            .created_at
    );
    stage.close().await
}
