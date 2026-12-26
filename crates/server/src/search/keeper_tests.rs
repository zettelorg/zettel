use std::fs;

use anyhow::{Context as _, Result};
use tempfile::TempDir;
use zettel_api::{
    AccessChangeConsent, MovePage, NewPage, PageEdit, PageOrder, PageTitle, ParentRef, RestorePage,
    RestrictKeep, WorkspaceSlug,
};
use zettel_db::{DbError, Scope};

use super::super::shared::{PATIENCE, Patience, WRITERS};
use super::super::testing::Stage;
use super::*;

/// Numbers that look like chance, and are the same in every run.
struct Chance(u64);

impl Chance {
    fn below(&mut self, count: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let count = u64::try_from(count).unwrap();
        usize::try_from((self.0 >> 33) % count).unwrap()
    }
}

fn title(text: String) -> PageTitle {
    PageTitle::try_from(text).unwrap()
}

/// Something that the owner does to one of the pages, if it can be done.
async fn change(
    stage: &Stage,
    owner: &Scope,
    pages: &mut Vec<PageId>,
    chance: &mut Chance,
) -> Result<()> {
    let (db, number) = (stage.db(), chance.below(1000));
    let page = pages[chance.below(pages.len())];
    let other = ParentRef::Page {
        page_id: pages[chance.below(pages.len())],
    };
    let anywhere = if chance.below(2) == 0 {
        other
    } else {
        stage.pages.private.top()
    };
    let done = match chance.below(8) {
        0 | 1 => {
            let new = NewPage {
                parent: other,
                order: PageOrder::Last,
                title: title(format!("New {number}")),
                icon: None,
            };
            let made = db.create_page(owner, &new).await;
            made.map(|page| pages.push(page.node.id))
        }
        2 => {
            let edit = PageEdit::SetTitle {
                title: title(format!("Changed {number}")),
                expected: None,
            };
            db.edit_page(owner, page, &edit).await.map(drop)
        }
        3 => db.trash_page(owner, page).await,
        4 => db
            .restore_page(owner, page, &RestorePage::Original)
            .await
            .map(drop),
        5 => db.restrict_page(owner, page, RestrictKeep::OnlyMe).await,
        6 => db.delete_page(owner, page).await,
        _ => {
            let to = MovePage {
                parent: anywhere,
                order: PageOrder::First,
                access_change: AccessChangeConsent::Accept,
            };
            db.move_page(owner, page, &to).await.map(drop)
        }
    };
    match done {
        // Not everything can be done with every page: it may be in the trash.
        Ok(()) | Err(DbError::Refused(_)) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

/// The server stops at any point, and somebody changes pages while there is none.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_index_is_whole_again_wherever_its_server_has_stopped() -> Result<()> {
    let home = TempDir::new()?;
    let cache = home.path().join("zettel");
    let mut stage = Stage::with(Some(&cache), PATIENCE).await?;
    stage.many(700, "Filling", "of no interest").await?;
    let mut chance = Chance(11);
    let mut pages = vec![stage.pages.root, stage.pages.child, stage.pages.extended];
    for round in 0..8 {
        let owner = stage.scope(&stage.world.a.owner).await?;
        if round % 2 == 0 {
            stage.search().begin();
        }
        for _ in 0..chance.below(12) {
            change(&stage, &owner, &mut pages, &mut chance).await?;
        }
        // Somewhere in the middle of whatever it does.
        for _ in 0..chance.below(400) {
            tokio::task::yield_now().await;
        }
        stage.restart(Some(&cache)).await;
        let owner = stage.scope(&stage.world.a.owner).await?;
        change(&stage, &owner, &mut pages, &mut chance).await?;
    }
    stage.settle().await?;
    // It was kept, and not made anew each time.
    let folder = cache.join("search").join(stage.workspace().0.to_string());
    assert!(folder.join("meta.json").exists());
    stage.close().await
}

/// Every write of the tree and of access announces the pages of which search has something else.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_change_is_missed_while_the_server_runs() -> Result<()> {
    let stage = Stage::new().await?;
    let owner = stage.scope(&stage.world.a.owner).await?;
    let mut pages = vec![stage.pages.root, stage.pages.child, stage.pages.extended];
    let mut chance = Chance(23);
    stage.settle().await?;
    for _ in 0..60 {
        change(&stage, &owner, &mut pages, &mut chance).await?;
        if chance.below(6) == 0 {
            stage.settle().await?;
        }
    }
    stage.settle().await?;
    // And not because it was compared again: that would take an hour.
    stage.close().await
}

/// What somebody did in the database behind the back of the server, for example with a backup. The server
/// hears that anything may have changed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn whoever_does_not_know_what_changed_compares_everything() -> Result<()> {
    let stage = Stage::new().await?;
    stage.settle().await?;
    let member = stage.scope(&stage.world.a.member).await?;
    let quiet = "UPDATE pages SET title = $1 WHERE title = $2";
    stage.test_db.run(quiet, &["Harbour", "Plan"]).await?;
    assert_eq!(stage.lacks().await?, 1);
    assert_eq!(stage.titles(&member, "harbour").await?, [""; 0]);
    stage.search().desk(stage.workspace()).is_unsure();
    stage.settle().await?;
    assert_eq!(stage.titles(&member, "harbour").await?, ["Harbour"]);

    // More changes than anybody remembers: only their number is known.
    stage.many(700, "Filling", "a lighthouse").await?;
    let desk = stage.search().desk(stage.workspace());
    let unknown = std::iter::repeat_with(PageId::generate);
    desk.note(unknown.take(10_001)).ok().context("closed")?;
    stage.settle().await?;

    let gone = "DELETE FROM pages WHERE title = $1";
    stage.test_db.run(gone, &["Filling 7"]).await?;
    assert_eq!(stage.lacks().await?, 1);
    desk.is_unsure();
    stage.settle().await?;
    stage.close().await
}

/// A keeper that a test leads step by step.
fn by_hand(stage: &Stage) -> Keeper {
    Keeper {
        shared: Arc::clone(&stage.search().shared),
        desk: Arc::new(Desk::new(stage.workspace())),
        folder: None,
        live: None,
        next: None,
        begins_anew: false,
    }
}

impl Keeper {
    /// Until there is nothing more to do.
    async fn finish(&mut self) {
        while self.step().await.unwrap() != After::Rest {}
    }

    /// Notes a page, and waits until it is time to read it.
    async fn hears_of(&self, page: PageId) {
        self.desk.note([page]).unwrap();
        self.desk.work().await;
        self.desk.work().await;
    }

    fn index(&self) -> &Arc<Index> {
        &self.live.as_ref().unwrap().copy.index
    }
}

async fn rename(stage: &Stage, page: PageId, to: &str) -> Result<()> {
    let sql = "UPDATE pages SET title = $2 WHERE id = $1::uuid";
    stage.test_db.run(sql, &[&page.0.to_string(), to]).await?;
    Ok(())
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

/// Pages change, move and go while the new index is being made, and the old one answers.
#[tokio::test]
async fn a_new_index_has_what_changed_while_it_was_made() -> Result<()> {
    let home = TempDir::new()?;
    let cache = home.path().join("zettel");
    let stage = Stage::with(Some(&cache), PATIENCE).await?;
    stage.many(1300, "Filling", "of no interest").await?;
    let mut keeper = by_hand(&stage);
    keeper.finish().await;
    let before = Arc::clone(keeper.index());
    keeper.desk.ask_for_rebuild();
    let owner = stage.scope(&stage.world.a.owner).await?;
    let changed = [stage.pages.root, stage.pages.child, stage.pages.extended];
    let mut parts = 0;
    while keeper.step().await.unwrap() != After::Rest {
        if keeper.next.is_some() {
            assert!(Arc::ptr_eq(&before, keeper.index()), "the old one answers");
            if let Some(page) = changed.get(parts) {
                rename(&stage, *page, "Harbour").await?;
                keeper.hears_of(*page).await;
                if parts == 1 {
                    stage.db().trash_page(&owner, *page).await?;
                }
            }
            parts += 1;
        }
    }
    assert!(parts > 3, "it was made in one go");
    assert!(!Arc::ptr_eq(&before, keeper.index()));
    assert_eq!(stage.lacks_in(keeper.index()).await?, 0);
    let folder = cache.join("search");
    let folders =
        fs::read_dir(&folder)?.filter_map(|entry| entry.ok()?.file_name().into_string().ok());
    let mut folders: Vec<_> = folders.collect();
    folders.sort_unstable();
    assert_eq!(
        folders,
        [stage.workspace().0.to_string(), "lock".to_owned()]
    );
    // It can be written to, which one could not whose folder was given another name.
    rename(&stage, stage.pages.diary, "Log").await?;
    keeper.hears_of(stage.pages.diary).await;
    keeper.finish().await;
    assert_eq!(stage.lacks_in(keeper.index()).await?, 0);
    drop(keeper);
    stage.close().await
}

/// What is read from the database and written at the same time has a bound, however many indexes are behind.
#[tokio::test]
async fn whoever_reads_waits_for_a_turn() -> Result<()> {
    let stage = Stage::new().await?;
    let mut keeper = by_hand(&stage);
    keeper.finish().await;
    rename(&stage, stage.pages.root, "Harbour").await?;
    keeper.hears_of(stage.pages.root).await;
    let shared = Arc::clone(&keeper.shared);
    let turns = u32::try_from(shared.turns.available_permits())?;
    let others = shared.turns.acquire_many(turns).await?;
    let mut step = Box::pin(keeper.step());
    // A slow machine only makes this less strict.
    let early = tokio::time::timeout(Duration::from_millis(200), &mut step).await;
    assert!(early.is_err(), "{early:?}");
    drop(others);
    assert_eq!(step.await.unwrap(), After::GoOn);
    assert_eq!(stage.lacks_in(keeper.index()).await?, 0);
    drop(keeper);
    stage.close().await
}

/// Two indexes of one workspace are written then. If every workspace held one writer and waited for a second, none
/// would ever get it.
#[tokio::test]
async fn whoever_waits_for_a_writer_has_none() -> Result<()> {
    let stage = Stage::new().await?;
    stage.many(1300, "Filling", "of no interest").await?;
    let mut keeper = by_hand(&stage);
    keeper.finish().await;
    let before = Arc::clone(keeper.index());
    assert!(keeper.live.as_ref().unwrap().copy.has_writer());
    let mut others = Vec::new();
    for _ in 1..WRITERS {
        others.push(keeper.shared.writers.place().await?);
    }

    keeper.desk.ask_for_rebuild();
    let mut has_changed = false;
    while keeper.step().await.unwrap() != After::Rest {
        let is_written = |next: &Next| next.copy.has_writer();
        if !has_changed && keeper.next.as_ref().is_some_and(is_written) {
            // Now the old one needs it again.
            rename(&stage, stage.pages.root, "Harbour").await?;
            keeper.hears_of(stage.pages.root).await;
            has_changed = true;
        }
    }
    assert!(has_changed);
    assert!(!Arc::ptr_eq(&before, keeper.index()));
    assert_eq!(stage.lacks_in(keeper.index()).await?, 0);
    drop((keeper, others));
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_index_that_nobody_uses_is_closed_and_opened_again() -> Result<()> {
    let home = TempDir::new()?;
    let cache = home.path().join("zettel");
    let at_once = Patience {
        writer: Duration::ZERO,
        index: Duration::ZERO,
        crowded: Duration::ZERO,
    };
    let stage = Stage::with(Some(&cache), at_once).await?;
    let member = stage.scope(&stage.world.a.member).await?;
    for number in 0..10 {
        let harbour = format!("Harbour{number}");
        rename(&stage, stage.pages.root, &harbour).await?;
        let desk = stage.search().desk(stage.workspace());
        // It may have been opened a moment ago, before the page had this name.
        desk.is_unsure();
        while !desk.is_closed() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(stage.titles(&member, &harbour).await?, [harbour.as_str()]);
    }
    stage.close().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_index_of_a_deleted_workspace_goes_at_once() -> Result<()> {
    let home = TempDir::new()?;
    let cache = home.path().join("zettel");
    let stage = Stage::with(Some(&cache), PATIENCE).await?;
    stage.settle().await?;
    let folder = cache.join("search").join(stage.workspace().0.to_string());
    assert!(folder.exists());
    let owner = stage.scope(&stage.world.a.owner).await?;
    let slug = WorkspaceSlug::try_from(stage.world.a.slug.clone())?;
    stage.db().delete_workspace(&owner, &slug).await?;
    while folder.exists() || !stage.search().shared.desks().is_empty() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    stage.close().await
}

/// One that has a lot to read does not keep others waiting: they take turns.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_large_workspace_keeps_no_other_waiting() -> Result<()> {
    let stage = Stage::new().await?;
    stage.many(6_000, "Filling", "of no interest").await?;
    let large = stage.search().desk(stage.workspace());
    // It has begun, and has eleven parts before it.
    let (_, open) = stage.open().await?;
    assert!(matches!(open.standing, Standing::Behind(_)));
    let small = stage.search().desk(stage.world.b.id);
    small.whole().await.ok().context("closed")?;
    let report = large.report(stage.db()).await.ok().context("closed")?;
    assert!(
        matches!(report.standing, Standing::Behind(_)),
        "the large one was first"
    );
    large.whole().await.ok().context("closed")?;
    assert_eq!(stage.lacks().await?, 0);
    stage.close().await
}

/// The folder cannot be used, for example because others can look into it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_a_folder_search_works_all_the_same() -> Result<()> {
    let home = TempDir::new()?;
    let file = home.path().join("file");
    fs::write(&file, "")?;
    let stage = Stage::with(Some(&file), PATIENCE).await?;
    let member = stage.scope(&stage.world.a.member).await?;
    assert_eq!(stage.titles(&member, "plan").await?, ["Plan"]);
    stage.search().desk(stage.workspace()).ask_for_rebuild();
    stage.settle().await?;
    assert_eq!(stage.titles(&member, "plan").await?, ["Plan"]);
    stage.close().await
}
