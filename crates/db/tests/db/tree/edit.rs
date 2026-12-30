//! Titles and icons, and the date of the last edit.

use std::collections::BTreeMap;

use anyhow::Result;
use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    AccessChangeConsent, ApiErrorCode, Icon, MovePage, OtherName, PageEdit, PageId, PageOrder,
    PageTitle, RestorePage, SubpageCopy,
};

use super::support::{Stage, announced, below, same_list};
use crate::support::{copy_pages, refused_as};

fn title(text: &str) -> Result<PageEdit> {
    let title = PageTitle::try_from(text.to_owned())?;
    Ok(PageEdit::SetTitle {
        title,
        expected: None,
    })
}

fn icon(text: &str) -> Result<PageEdit> {
    let icon = Icon::try_from(text.to_owned())?;
    Ok(PageEdit::SetIcon { icon })
}

fn other_names(names: &[&str]) -> Result<PageEdit> {
    let names = names
        .iter()
        .map(|name| OtherName::try_from((*name).to_owned()));
    Ok(PageEdit::SetOtherNames {
        names: names.collect::<Result<_, _>>()?,
    })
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

#[tokio::test]
async fn a_page_gets_other_names_beside_its_title() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let version = "SELECT search_version::text FROM pages WHERE id = $1::uuid";
    let version = async || stage.test_db.texts(version, &[&page.0.to_string()]).await;
    let mut signals = stage.db.signals();
    let several: &[&[&str]] = &[&["Costs", "Übersicht"], &["Übersicht"], &[]];
    for names in several {
        let before = version().await?;
        let edit = other_names(names)?;
        let node = stage.db.edit_page(&stage.member, page, &edit).await?.node;
        let shown: Vec<_> = node.other_names.iter().map(OtherName::as_str).collect();
        assert_eq!((node.title.as_str(), shown.as_slice()), ("Budget", *names));
        let told = same_list(stage.pages.team.list, &[page]);
        assert_eq!(announced(&mut signals)?, [told]);
        let after = version().await?;
        assert_ne!(after, before, "search does not find it by {names:?}");
        stage.db.edit_page(&stage.member, page, &edit).await?;
        announced(&mut signals)?;
        assert_eq!(version().await?, after, "they are the same");
    }
    let (guest, page) = (&stage.guest, stage.pages.extended);
    let refused = stage
        .db
        .edit_page(guest, page, &other_names(&["Mine"])?)
        .await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Forbidden));
    stage.close().await
}

/// When a page was edited last, and by whom.
type Edited = (OffsetDateTime, Option<Uuid>);

/// When each page was last edited.
async fn dates(stage: &Stage) -> Result<BTreeMap<Uuid, Edited>> {
    let edited = "SELECT id, updated_at, edited_by FROM pages";
    let edited: Vec<(Uuid, OffsetDateTime, Option<Uuid>)> = sqlx::query_as(edited)
        .fetch_all(stage.test_db.pool())
        .await?;
    Ok(edited
        .into_iter()
        .map(|(id, at, by)| (id, (at, by)))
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
    let unchanged = async |what: &str| {
        let now = dates(&stage).await?;
        let kept = now.iter().filter(|(page, _)| old.contains_key(page));
        let newer: Vec<_> = kept
            .filter(|(page, at)| old.get(page) != Some(at))
            .collect();
        assert_eq!(newer.len(), 0, "{what}: {newer:?}");
        anyhow::Ok(())
    };
    let into = |parent, order| MovePage {
        parent,
        order,
        access_change: AccessChangeConsent::Accept,
    };
    let (root, child) = (pages.root, pages.child);

    db.edit_page(owner, child, &title("Budget")?).await?;
    unchanged("the title it has").await?;
    db.edit_page(owner, child, &icon("\u{1f41f}")?).await?;
    unchanged("an icon").await?;
    db.edit_page(owner, child, &PageEdit::ClearIcon).await?;
    unchanged("no icon").await?;
    db.edit_page(owner, child, &other_names(&["Costs"])?)
        .await?;
    unchanged("another name beside the title").await?;
    let first = into(below(root), PageOrder::First);
    db.move_page(owner, pages.extended, &first).await?;
    unchanged("another order").await?;
    db.move_page(owner, child, &into(pages.empty.top(), PageOrder::Last))
        .await?;
    unchanged("another space").await?;
    db.trash_page(owner, child).await?;
    unchanged("the trash").await?;
    db.restore_page(owner, child, &RestorePage::Original)
        .await?;
    unchanged("back").await?;
    db.trash_page(owner, child).await?;
    let elsewhere = RestorePage::Into {
        parent: below(root),
        access_change: AccessChangeConsent::Accept,
    };
    db.restore_page(owner, child, &elsewhere).await?;
    unchanged("to another place").await?;
    let copy = copy_pages(db, owner, root, SubpageCopy::All).await?.page;
    unchanged("a copy").await?;
    assert_eq!(copy.node.updated_at, copy.created_at);
    let since_yesterday = OffsetDateTime::from(copy.created_at) - old[&root.0].0;
    assert!(
        since_yesterday.whole_hours() > 22,
        "a copy is as old as the original"
    );

    let long = "UPDATE pages SET position = 'a0' || repeat('0', 61) || '1' WHERE id = $1";
    let long = sqlx::query(long).bind(pages.trashed.0);
    long.execute(stage.test_db.pool()).await?;
    let after_root = PageOrder::After { page_id: root };
    let made = stage
        .create(owner, pages.team.top(), after_root, "New")
        .await?
        .node;
    let short = "SELECT length(position) < 5 FROM pages WHERE id = $1";
    let short = sqlx::query_scalar(short).bind(pages.trashed.0);
    assert!(
        short.fetch_one(stage.test_db.pool()).await?,
        "nobody got a new position"
    );
    unchanged("new positions").await?;

    db.trash_page(owner, root).await?;
    db.delete_page(owner, root).await?;
    unchanged("what is above is deleted").await?;
    assert!(dates(&stage).await?.contains_key(&pages.restricted.0));

    let edited = db.edit_page(owner, made.id, &title("Newer")?).await?;
    assert!(edited.node.updated_at > made.updated_at);
    let louder = db.edit_page(owner, made.id, &title("NEWER")?).await?;
    assert!(louder.node.updated_at > edited.node.updated_at);
    let edited = db.edit_page(owner, made.id, &title("Newer")?).await?;
    let again = db.edit_page(owner, made.id, &title("Newer")?).await?;
    assert_eq!(again.node.updated_at, edited.node.updated_at);
    assert_eq!(again.created_at, made.updated_at, "when it was made stays");
    stage.close().await
}

/// Who edited each page called `$1` last, by which way and with which token.
const WRITTEN: &str = "SELECT concat_ws(' ', u.email, p.edited_via, p.edited_token) FROM pages p
                         LEFT JOIN users u ON u.id = p.edited_by WHERE p.title = $1";

/// Whoever makes a page or gives it another title is written down with it, and what they came by. The title that is
/// there already is no edit, so nobody new is written down for it.
#[tokio::test]
async fn who_edited_a_page_is_stored_with_the_edit() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, member, pages) = (&stage.db, &stage.member, &stage.pages);
    let program = stage.program_for(pages.team.id).await?;
    let person = stage.world.a.member.email.clone();
    let by_program = format!("{person} rest Script");
    let written = async |title: &str| {
        let lines = stage.test_db.texts(WRITTEN, &[title]).await?;
        anyhow::Ok(lines.into_iter().flatten().collect::<Vec<_>>())
    };
    let last = PageOrder::Last;
    let page = stage
        .create(&program, pages.team.top(), last, "Soup")
        .await?;
    let page = page.node.id;
    assert_eq!(written("Soup").await?, [by_program.as_str()]);

    db.edit_page(member, page, &title("Stew")?).await?;
    assert_eq!(written("Stew").await?, [person.as_str()]);
    db.edit_page(&program, page, &title("Stew")?).await?;
    assert_eq!(written("Stew").await?, [person.as_str()], "nothing changed");
    db.edit_page(&program, page, &title("Goulash")?).await?;
    assert_eq!(written("Goulash").await?, [by_program.as_str()]);

    // A copy is by whoever made it, with the pages below it.
    stage
        .create(&program, below(page), last, "Dumplings")
        .await?;
    copy_pages(db, member, page, SubpageCopy::All).await?;
    let mut both = written("Dumplings").await?;
    both.sort();
    assert_eq!(both, [person, by_program]);
    stage.close().await
}
