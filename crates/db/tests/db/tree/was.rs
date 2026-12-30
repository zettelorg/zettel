//! What an answer says about before: what a page was called, and where it was. Sent back, it undoes the change.

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessChangeConsent, ChangePage, ChangedPage, IconOrNone, MovePage, NewPlace, OtherName,
    PageEdit, PageId, PageMove, PageRestore, PageTitle, PageWas, PlaceWas, RestrictKeep,
    TokenActivityId, TokenScope,
};

use super::support::{Stage, below};
use crate::support::token_scope;

fn title(text: &str) -> Result<PageTitle> {
    Ok(PageTitle::try_from(text.to_owned())?)
}

fn into(place: NewPlace) -> PageMove {
    PageMove {
        place,
        access_change: AccessChangeConsent::Accept,
    }
}

/// The change that a program makes when it sends back what it was told.
fn back(was: PageWas) -> Result<PageEdit> {
    let PageWas {
        title,
        icon,
        other_names,
    } = was;
    let said = ChangePage {
        title,
        icon,
        other_names,
        ..ChangePage::default()
    };
    Ok(PageEdit::try_from(said)?)
}

/// The same for a move.
fn back_to(was: PlaceWas) -> Result<PageMove> {
    let to: MovePage = serde_json::from_value(serde_json::to_value(was)?)?;
    Ok(PageMove::try_from(to)?)
}

#[tokio::test]
async fn a_change_says_what_it_made_another_one_and_nothing_else() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, member, page) = (&stage.db, &stage.member, stage.pages.child);
    let names = vec![OtherName::try_from("Costs".to_owned())?];
    let said = ChangePage {
        title: Some(title("Budget")?),
        icon: Some(IconOrNone::try_from("\u{1f41f}".to_owned())?),
        other_names: Some(names.clone()),
        ..ChangePage::default()
    };
    let all = PageEdit::try_from(said)?;
    let changed = db.edit_page(member, page, &all).await?;
    // It had that title already.
    let was = PageWas {
        title: None,
        icon: Some(IconOrNone::NONE),
        other_names: Some(Vec::new()),
    };
    assert_eq!(changed.was, Some(was.clone()));
    assert_eq!(changed.node.other_names, names);
    assert_eq!(db.edit_page(member, page, &all).await?.was, None);

    let undone = db.edit_page(member, page, &back(was)?).await?;
    assert_eq!(
        (undone.node.icon, undone.node.other_names),
        (None, Vec::new())
    );
    stage.close().await
}

/// The place in words that bring the page back, however it is written there.
#[tokio::test]
async fn a_moved_page_goes_back_to_where_it_was() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, owner) = (&stage.db, &stage.owner);
    let top = stage.pages.empty.top();
    let mut made = Vec::new();
    for title in ["a", "b", "c"] {
        let page = stage.create(owner, NewPlace::last_in(top), title).await?;
        made.push(page.node.id);
    }
    let elsewhere = into(NewPlace::last_in(below(stage.pages.root)));
    for page in made {
        let moved = db.move_page(owner, page, &elsewhere).await?;
        assert_ne!(stage.titles(top).await?, ["a", "b", "c"]);
        let was = moved.was.context("the owner sees the space")?;
        db.move_page(owner, page, &back_to(was)?).await?;
        assert_eq!(stage.titles(top).await?, ["a", "b", "c"]);
    }
    stage.close().await
}

/// Whoever moves a page is told of no page beside it that they cannot see, nor of what it is in if they cannot see that.
#[tokio::test]
async fn where_a_page_was_is_told_as_far_as_its_reader_sees() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, owner, member) = (&stage.db, &stage.owner, &stage.member);
    let top = stage.pages.team.top();
    let place = async |parent, title| {
        let made = stage
            .create(owner, NewPlace::last_in(parent), title)
            .await?;
        anyhow::Ok(made.node.id)
    };
    let folder = place(top, "Folder").await?;
    let [seen, hidden, trashed, last] = [
        place(below(folder), "seen").await?,
        place(below(folder), "hidden").await?,
        place(below(folder), "trashed").await?,
        place(below(folder), "last").await?,
    ];
    db.restrict_page(owner, hidden, RestrictKeep::OnlyMe)
        .await?;
    db.trash_page(owner, trashed).await?;
    let away = into(NewPlace::last_in(top));
    let after = |was: Option<PlaceWas>| was.and_then(|was| was.after_page_id);
    let moved = db.move_page(member, last, &away).await?;
    let was = moved.was.context("they see the folder")?;
    assert_eq!((was.parent_page_id, was.position), (Some(folder), None));
    assert_eq!(was.after_page_id, Some(seen));
    db.move_page(owner, last, &into(NewPlace::last_in(below(folder))))
        .await?;
    // The owner sees one more, and nobody goes by one in the trash.
    let moved = db.move_page(owner, last, &away).await?;
    assert_eq!(after(moved.was), Some(hidden));

    // Out of the trash, to where it was and to another place.
    db.trash_page(member, seen).await?;
    let restored = db.restore_page(member, seen, &PageRestore::Original);
    assert_eq!(restored.await?.was, None);
    db.trash_page(member, seen).await?;
    let there = PageRestore::Into(away);
    let restored = db.restore_page(member, seen, &there);
    let was = restored.await?.was.context("they see the folder")?;
    let is_first = was.position.is_some() && was.after_page_id.is_none();
    assert_eq!((was.parent_page_id, is_first), (Some(folder), true));

    // The member has a page to themselves whose space they cannot open.
    let full = "UPDATE access_grants SET level = 40 WHERE access_list_id = $1::uuid";
    let list = stage.pages.shared_list.0.to_string();
    assert_ne!(stage.test_db.run(full, &[&list]).await?, 0);
    let moved = db.move_page(member, stage.pages.shared, &away).await?;
    assert_eq!(moved.was, None);
    stage.close().await
}

/// The line about a rename keeps what the page was called, for whoever can open the page still.
#[tokio::test]
async fn a_line_about_a_rename_says_what_the_page_was_called() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, page) = (&stage.db, &stage.world.a, stage.pages.child);
    let program = token_scope(&stage.test_db, db, a, &a.member, TokenScope::Write).await?;
    let rename = async |page: PageId, to: &str| -> Result<ChangedPage> {
        let line = TokenActivityId::generate();
        let subject = Some(page.0);
        let begun = db.begin_activity(program.clone(), line, "change_page", subject);
        let edit = PageEdit::of_title(title(to)?, None);
        Ok(db.edit_page(&begun.await?, page, &edit).await?)
    };
    let changed = rename(page, "Money").await?;
    // Nothing became another one.
    rename(page, "Money").await?;
    let lines = async || {
        let lines = db.token_activity(&stage.member, None).await?.entries;
        let lines = lines.into_iter().filter(|it| it.operation == "change_page");
        anyhow::Ok(lines.map(|it| it.was).collect::<Vec<_>>())
    };
    assert_eq!(lines().await?, [None, changed.was.clone()]);
    let was = changed.was.context("it had another title")?;
    assert_eq!(was.title, Some(title("Budget")?));

    // They lose the page, and with it what it was called.
    db.restrict_page(&stage.owner, page, RestrictKeep::OnlyMe)
        .await?;
    assert_eq!(lines().await?, [None, None]);
    stage.close().await
}
