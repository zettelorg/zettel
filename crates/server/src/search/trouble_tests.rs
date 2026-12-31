//! What becomes of an index when something goes wrong.

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt as _;
use std::sync::Arc;
use zettel_test_support::until_equal;

use anyhow::{Context as _, Result, anyhow};
use serde_json::Value;
use tempfile::TempDir;
use zettel_api::{NewPlace, PageDraft, PageTitle, SearchCoverage};
use zettel_db::{Committed, ReadableLists};

use super::super::listen::listen;
use super::super::shared::{PATIENCE, Patience};
use super::super::testing::{POISON, Stage, query};
use super::tests::{by_hand, rename};
use super::*;

/// Nobody can read these into an index. That is no reason to lose the others, or to begin again.
#[tokio::test]
async fn a_page_that_nobody_can_read_is_left_out_and_no_other() -> Result<()> {
    let stage = Stage::new().await?;
    let member = stage.scope(&stage.world.a.member).await?;
    let mut keeper = by_hand(&stage);
    keeper.finish().await;
    let index = Arc::clone(keeper.index());
    stage.many(700, "Filling", "of no interest").await?;
    let in_text = stage.page("Harbour", &["A lighthouse", POISON]).await?;
    let in_title = stage.page(POISON, &["A lighthouse"]).await?;
    keeper.desk.is_unsure();
    keeper.finish().await;
    assert!(Arc::ptr_eq(&index, keeper.index()), "it was thrown away");
    // It is not tried again before the page changes.
    assert_eq!(stage.lacks_in(keeper.index()).await?, 0);

    let found = async |search: Value| {
        let answer = stage.ask(&member, search).await;
        let answer = answer.map_err(|error| anyhow!("{error:?}"))?;
        let hits = answer.items.into_iter();
        anyhow::Ok(
            hits.map(|hit| (hit.page.id, hit.coverage))
                .collect::<Vec<_>>(),
        )
    };
    let in_part = SearchCoverage::InPart;
    stage.search().desk(stage.workspace());
    stage.settle().await?;
    assert_eq!(found(query("harbour")).await?, [(in_text, in_part)]);
    assert_eq!(found(query("lighthouse")).await?, []);
    // It is still in the lists of pages.
    let newest = found(query("")).await?;
    assert!(
        newest.iter().any(|(page, _)| *page == in_title),
        "{newest:?}"
    );
    assert_eq!(stage.titles(&member, "filling 700").await?.len(), 20);

    rename(&stage, in_title, "Medlar").await?;
    keeper.hears_of(in_title).await;
    keeper.finish().await;
    assert_eq!(stage.lacks_in(keeper.index()).await?, 0);
    drop(keeper);
    stage.close().await
}

/// If it is not a page, an index is made anew. If that is of no use, nobody throws one away after the other.
#[tokio::test]
async fn an_index_is_thrown_away_once_for_a_panic() -> Result<()> {
    let stage = Stage::new().await?;
    let mut keeper = by_hand(&stage);
    keeper.finish().await;
    let panic = || {
        let cause = Cause::Panic("as the test wants it".to_owned());
        Failed::Live(Trouble::Index(Broken::Damaged(cause)))
    };
    let first = Arc::clone(keeper.index());
    keeper.recover(panic(), 0).await;
    keeper.finish().await;
    let second = Arc::clone(keeper.index());
    assert!(!Arc::ptr_eq(&first, &second));
    keeper.recover(panic(), 0).await;
    keeper.finish().await;
    assert!(Arc::ptr_eq(&second, keeper.index()));
    drop(keeper);
    stage.close().await
}

/// The old index needs the room on the disk.
#[tokio::test]
async fn a_new_index_that_is_not_finished_leaves_nothing_behind() -> Result<()> {
    let home = TempDir::new()?;
    let stage = Stage::with(Some(&home.path().join("zettel")), PATIENCE).await?;
    stage.many(1300, "Filling", "of no interest").await?;
    let mut keeper = by_hand(&stage);
    keeper.finish().await;
    let index = Arc::clone(keeper.index());
    keeper.desk.ask_for_rebuild();
    while keeper
        .next
        .as_ref()
        .is_none_or(|next| !next.copy.has_writer())
    {
        keeper.step().await.unwrap();
    }
    let folder = keeper.folder.clone().context("in memory")?;
    assert!(folder.next.exists());
    let full = Broken::NotWritten(Cause::File);
    keeper.recover(Failed::Next(Trouble::Index(full)), 0).await;
    assert!(!folder.next.exists() && folder.current.exists());
    keeper.finish().await;
    assert!(Arc::ptr_eq(&index, keeper.index()));
    drop(keeper);
    stage.close().await
}

/// What could not be stored is missing, and whoever can read it is told so. So is an admin.
#[tokio::test]
async fn nobody_is_told_that_all_is_well_while_something_is_not_stored() -> Result<()> {
    let stage = Stage::new().await?;
    let mut keeper = by_hand(&stage);
    keeper.finish().await;
    let guest = stage.scope(&stage.world.a.guest).await?;
    let member = stage.scope(&stage.world.a.member).await?;
    let team = stage.db().readable_lists(&member).await?;
    let others = stage.db().readable_lists(&guest).await?;
    let behind_for = |keeper: &Keeper, lists: &ReadableLists| {
        let standing = keeper.desk.standing();
        (standing != Standing::Whole, standing.is_behind_for(lists))
    };
    assert_eq!(behind_for(&keeper, &team), (false, false));
    let page = stage.pages.child;
    rename(&stage, page, "Harbour").await?;
    keeper.hears_of(page).await;
    let away = "ALTER TABLE page_projection RENAME TO away";
    stage.test_db.run(away, &[]).await?;
    let failed = keeper.step().await.unwrap_err();
    keeper.recover(failed, 0).await;
    assert_eq!(behind_for(&keeper, &team), (true, true));
    assert_eq!(behind_for(&keeper, &others), (true, false));
    let back = "ALTER TABLE away RENAME TO page_projection";
    stage.test_db.run(back, &[]).await?;
    keeper.finish().await;
    assert_eq!(behind_for(&keeper, &team), (false, false));
    drop(keeper);
    stage.close().await
}

/// Whoever listens has missed commits, or nobody knows what became of one. The index is compared at once, and not only
/// when somebody happens to change a page.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn whatever_was_not_heard_is_made_up_for() -> Result<()> {
    let stage = Stage::new().await?;
    let shared = &stage.search().shared;
    shared.desk(stage.workspace());
    stage.settle().await?;
    let nothing = || Arc::new(Committed::Account(Vec::new()));
    for (name, missed) in [
        ("Harbour", vec![nothing(), nothing(), nothing()]),
        ("Medlar", vec![Arc::new(Committed::Resync)]),
    ] {
        rename(&stage, stage.pages.root, name).await?;
        assert_eq!(stage.lacks().await?, 1);
        // There is only room for one.
        let (tell, told) = tokio::sync::broadcast::channel(1);
        for commit in missed {
            tell.send(commit)?;
        }
        drop(tell);
        listen(Arc::clone(shared), told).await;
        stage.settle().await?;
    }
    stage.close().await
}

#[tokio::test]
async fn what_fails_is_done_again() -> Result<()> {
    let stage = Stage::new().await?;
    let mut keeper = by_hand(&stage);
    keeper.finish().await;
    let page = stage.pages.root;
    rename(&stage, page, "Harbour").await?;
    let away = "ALTER TABLE page_projection RENAME TO away";
    stage.test_db.run(away, &[]).await?;
    keeper.hears_of(page).await;
    let failed = keeper.step().await.unwrap_err();
    assert!(
        matches!(failed, Failed::Live(Trouble::Database(_))),
        "{failed:?}"
    );
    keeper.recover(failed, 0).await;
    let back = "ALTER TABLE away RENAME TO page_projection";
    stage.test_db.run(back, &[]).await?;
    assert_eq!(stage.lacks_in(keeper.index()).await?, 1);
    keeper.finish().await;
    assert_eq!(stage.lacks_in(keeper.index()).await?, 0);

    // An index that cannot be written stays, and after some time another one is made beside it.
    let full = || {
        Failed::Live(Trouble::Index(Broken::NotWritten(
            zettel_index::Cause::File,
        )))
    };
    let index = Arc::clone(keeper.index());
    keeper.recover(full(), 0).await;
    keeper.finish().await;
    assert!(Arc::ptr_eq(&index, keeper.index()));
    keeper.recover(full(), HOPELESS).await;
    keeper.finish().await;
    assert!(!Arc::ptr_eq(&index, keeper.index()));
    assert_eq!(stage.lacks_in(keeper.index()).await?, 0);
    // Whoever stops waits for everybody who can still write.
    drop(keeper);
    stage.close().await
}

/// Whatever became of the files, everything is found again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_damaged_index_is_made_anew() -> Result<()> {
    let home = TempDir::new()?;
    let cache = home.path().join("zettel");
    let mut stage = Stage::with(Some(&cache), PATIENCE).await?;
    stage.page("Harbour", &["The lighthouse"]).await?;
    stage.settle().await?;
    let folder = cache.join("search").join(stage.workspace().0.to_string());
    for how in ["cut", "gone", "empty folder", "no folder"] {
        stage.search().stop().await;
        let file = fs::read_dir(&folder)?
            .filter_map(|entry| Some(entry.ok()?.path()))
            .find(|path| path.extension().is_some_and(|it| it == "term"))
            .context("no file with words")?;
        match how {
            "cut" => fs::write(&file, &fs::read(&file)?[..20])?,
            "gone" => fs::remove_file(&file)?,
            "no folder" => fs::remove_dir_all(&folder)?,
            _ => {
                fs::remove_dir_all(&folder)?;
                fs::create_dir(&folder)?;
            }
        }
        stage.restart(Some(&cache)).await;
        let member = stage.scope(&stage.world.a.member).await?;
        assert_eq!(
            stage.titles(&member, "lighthouse").await?,
            ["Harbour"],
            "{how}"
        );
        stage.settle().await?;
    }

    // While it is open: whoever searches says so, and it is as if nothing had happened.
    let member = stage.scope(&stage.world.a.member).await?;
    let (desk, open) = stage.open().await?;
    desk.is_damaged(&open.index);
    assert_eq!(stage.titles(&member, "lighthouse").await?, ["Harbour"]);
    let (_, now) = stage.open().await?;
    assert!(!Arc::ptr_eq(&open.index, &now.index));
    // Somebody who was slower finds the same about the old one. Nobody throws the new one away.
    desk.is_damaged(&open.index);
    let (_, still) = stage.open().await?;
    assert!(Arc::ptr_eq(&still.index, &now.index));
    stage.close().await
}

/// The files of an index can no longer be written. Another one is made and takes its place, and nobody has to do
/// anything: a page that is made meanwhile is found.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_index_that_cannot_be_written_is_replaced() -> Result<()> {
    let quick = Patience {
        writer: Duration::from_millis(1),
        again: [Duration::from_millis(5); 3],
        ..PATIENCE
    };
    for what in ["the folder is closed", "its list is gone"] {
        let home = TempDir::new()?;
        let cache = home.path().join("zettel");
        let stage = Stage::with(Some(&cache), quick).await?;
        stage.many(600, "Filling", "of no interest").await?;
        stage.search().desk(stage.workspace()).is_unsure();
        stage.settle().await?;
        let member = stage.scope(&stage.world.a.member).await?;
        let folder = cache.join("search").join(stage.workspace().0.to_string());
        if what == "its list is gone" {
            fs::rename(folder.join("meta.json"), home.path().join("away"))?;
        } else {
            fs::set_permissions(&folder, Permissions::from_mode(0o500))?;
        }
        let owner = stage.scope(&stage.world.a.owner).await?;
        let new = PageDraft {
            place: NewPlace::last_in(stage.pages.team.top()),
            title: PageTitle::try_from("Marigold".to_owned())?,
            icon: None,
            markdown: None,
            tags: Vec::new(),
        };
        stage.db().create_page(&owner, &new).await?;
        let found = vec!["Marigold".to_owned()];
        until_equal("the new page is found", &found, async || {
            stage.titles(&member, "marigold").await
        })
        .await?;
        stage.settle().await?;
        stage.search().stop().await;
        let left = fs::read_dir(cache.join("search"))?.count();
        assert_eq!(left, 2, "{what}: there is more than the index and the lock");
        stage.close().await?;
    }
    Ok(())
}

/// Somebody put the files back as another user, or the disk cannot read one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_index_that_may_not_be_read_is_made_anew() -> Result<()> {
    let home = TempDir::new()?;
    let cache = home.path().join("zettel");
    let mut stage = Stage::with(Some(&cache), PATIENCE).await?;
    stage.settle().await?;
    stage.search().stop().await;
    let folder = cache.join("search").join(stage.workspace().0.to_string());
    fs::set_permissions(folder.join("meta.json"), Permissions::from_mode(0o000))?;
    stage.restart(Some(&cache)).await;
    let member = stage.scope(&stage.world.a.member).await?;
    assert_eq!(stage.titles(&member, "plan").await?, ["Plan"]);
    stage.close().await
}

/// The disk is too small. Whoever searches is told that there is no search, and not that it is being made for ever. An
/// index that had nearly everything goes on.
#[tokio::test]
async fn an_index_that_never_was_whole_and_cannot_be_written_is_none() -> Result<()> {
    let stage = Stage::new().await?;
    stage.many(700, "Filling", "of no interest").await?;
    let member = stage.scope(&stage.world.a.member).await?;
    let lists = stage.db().readable_lists(&member).await?;
    let full = || Failed::Live(Trouble::Index(Broken::NotWritten(Cause::File)));
    let mut keeper = by_hand(&stage);
    keeper.step().await.unwrap();
    let desk = Arc::clone(&keeper.desk);
    let can_search = async || desk.open(stage.db(), &lists).await.unwrap().is_some();
    assert!(can_search().await);
    keeper.recover(full(), 0).await;
    assert!(!can_search().await);
    assert!(desk.report(stage.db()).await.unwrap().is_none());
    // It says so until there is one, and not in turns with something else.
    keeper.step().await.unwrap();
    keeper.tell_trouble(false);
    assert!(!can_search().await);
    keeper.finish().await;
    keeper.tell_trouble(false);
    assert!(can_search().await);
    keeper.recover(full(), 0).await;
    assert!(can_search().await);
    drop(keeper);
    stage.close().await
}
