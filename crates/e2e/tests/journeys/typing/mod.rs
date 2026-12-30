//! People who type on pages together, while everything around them breaks.
//!
//! One rule for all of it: what the server has called saved is there, whatever happened, and everything else
//! is still in the browser that it was typed in. In the end every line is on the page once.

pub(crate) mod measure;
pub(crate) mod typist;

use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use futures_util::future::try_join_all;
use tokio::sync::watch;
use zettel_api::{PageId, PageServerMessage, StorageState};
use zettel_e2e::{Commit, Settings, Stage, Wire, free_address, rounds, until};
use zettel_test_support::page_client::{Address, Gone};
use zettel_test_support::{Browser, OwnPostgres, PageClient, TestDb};

use typist::{Typist, expect_once, read};

use crate::imports::gate;

/// So many people on each of two pages.
const ON_EACH: u32 = 4;

/// Where a page is.
pub(crate) fn at(stage: &Stage, page: PageId) -> Address {
    Address {
        server: stage.server.settings().address(),
        workspace: stage.world.a.id,
        page,
    }
}

fn typists(stage: &Stage, round: u32) -> Result<Vec<Typist>> {
    let a = &stage.world.a;
    let actors = [&a.owner, &a.admin, &a.member];
    let numbers = 0..2 * ON_EACH;
    let typists = numbers.map(|number| {
        let page = [stage.pages.root, stage.pages.child][number as usize % 2];
        let actor = actors[number as usize % 3];
        Typist::new(actor, at(stage, page), 1_000 * (round + 1) + number)
    });
    typists.collect()
}

async fn come(typists: &mut [Typist]) -> Result<Vec<PageClient>> {
    try_join_all(typists.iter_mut().map(Typist::come)).await
}

/// Everything that was confirmed is there. Then everybody comes back, and all of it is, once.
async fn expect_all(stage: &Stage, typists: &mut [Typist]) -> Result<()> {
    let server = stage.server.settings().address();
    typists.iter_mut().for_each(|typist| typist.move_to(server));
    for page in [stage.pages.root, stage.pages.child] {
        let lines = read(at(stage, page), &stage.world.a.owner).await?;
        let theirs = typists.iter().filter(|typist| typist.page() == page);
        expect_once(&lines, theirs.flat_map(Typist::confirmed)).context("confirmed")?;
    }
    try_join_all(typists.iter_mut().map(|typist| typist.finish())).await?;
    for page in [stage.pages.root, stage.pages.child] {
        let lines = read(at(stage, page), &stage.world.a.owner).await?;
        let theirs = typists.iter().filter(|typist| typist.page() == page);
        expect_once(&lines, theirs.flat_map(Typist::typed)).context("typed")?;
    }
    Ok(())
}

#[tokio::test]
async fn a_server_that_is_killed_has_everything_that_it_called_saved() -> Result<()> {
    let mut unconfirmed = 0;
    for rounds in rounds(8)? {
        let mut stage = Stage::new().await?;
        gate::install_everywhere(&stage).await?;
        for round in rounds {
            let mut typists = typists(&stage, round)?;
            let open = come(&mut typists).await?;
            let open = typists.iter_mut().zip(open);
            // Everybody has something that is saved before it can end, however slow the machine is.
            let open = try_join_all(open.map(|(typist, mut open)| async {
                typist.type_one(&mut open).await?;
                open.saved().await?;
                anyhow::Ok((typist, open))
            }))
            .await?;
            let open = open.into_iter();
            let typing = try_join_all(open.map(|(typist, open)| typist.type_on(open)));
            let kill = async {
                // In the middle of a save, after another number of them each time. What is in that save was typed,
                // and nobody was told that it is saved.
                gate::close(&stage, "page_doc% %", round % 8 * 3).await?;
                gate::kill_there(&mut stage).await
            };
            tokio::try_join!(typing, kill)?;
            stage.server = stage.server.settings().clone().start().await?;
            for typist in &typists {
                unconfirmed += typist.typed().len() - typist.confirmed().len();
                ensure!(!typist.confirmed().is_empty(), "nothing was ever saved");
            }
            let checked = expect_all(&stage, &mut typists).await;
            checked.with_context(|| format!("round {round}"))?;
        }
        stage.end().await?;
    }
    // Otherwise it was never killed at a moment that matters.
    assert!(unconfirmed > 0);
    Ok(())
}

#[tokio::test]
async fn a_server_that_is_told_to_stop_saves_what_it_took_and_says_goodbye() -> Result<()> {
    let mut stage = Stage::new().await?;
    let mut typists: Vec<_> = [0, 1, 2]
        .into_iter()
        .map(|round| typists(&stage, round))
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .flatten()
        .collect();
    let mut open = come(&mut typists).await?;
    // In the last moment, everybody has just typed something.
    for (typist, open) in typists.iter_mut().zip(&mut open) {
        typist.type_one(open).await?;
    }
    stage.server.terminate()?;
    for (typist, mut open) in typists.iter_mut().zip(open) {
        let end = open.end().await?;
        ensure!(end == Gone::Closed(1001), "{end:?}");
        typist.leave(open);
    }
    let ended = stage.server.ends().await?;
    ensure!(ended.success(), "{ended}");
    // It has ended because everything was done, and not because its time was over.
    let log = stage.server.log();
    for gave_up in ["not everything could be saved", "did not finish in time"] {
        ensure!(!log.contains(gave_up), "{log}");
    }
    stage.server = stage.server.settings().clone().start().await?;
    expect_all(&stage, &mut typists).await?;
    stage.end().await
}

/// A server that reaches Postgres by way of the wire.
async fn stage_with_wire() -> Result<(Stage, Wire)> {
    let db = TestDb::new().await?;
    let wire = Wire::to(db.server()).await?;
    let settings = Settings::new(&db.url_through(wire.address()))?;
    Ok((Stage::with(db, &settings).await?, wire))
}

#[tokio::test]
async fn people_type_on_while_postgres_is_away_and_all_of_it_is_saved_afterwards() -> Result<()> {
    let (stage, mut wire) = stage_with_wire().await?;
    let mut typists = typists(&stage, 0)?;
    let mut open = come(&mut typists).await?;
    wire.cut().await;
    let degraded = PageServerMessage::Storage {
        state: StorageState::Degraded,
    };
    // Until everybody was told, and then for a while.
    let mut rounds = 0;
    while rounds < 100 {
        let is_told = |tab: &PageClient| tab.browser.said.contains(&degraded);
        rounds += u32::from(open.iter().all(is_told));
        for (typist, open) in typists.iter_mut().zip(&mut open) {
            typist.type_one(open).await?;
            open.listen(Duration::from_millis(5)).await?;
        }
    }
    for tab in &open {
        ensure!(tab.gone.is_none(), "somebody was closed: {:?}", tab.gone);
    }
    wire.mend().await?;
    for (typist, mut open) in typists.iter_mut().zip(open) {
        open.saved().await?;
        ensure!(open.gone.is_none(), "{:?}", open.gone);
        typist.leave(open);
    }
    expect_all(&stage, &mut typists).await?;
    stage.end().await
}

/// The owner of Postgres has turned off that a commit waits for the disk, as people do to have it faster.
/// The server asks for it all the same: what it has called saved is there after Postgres was killed.
///
/// This needs Docker, also where the other tests have a Postgres without it.
#[tokio::test]
async fn a_postgres_that_is_killed_has_everything_that_was_called_saved() -> Result<()> {
    let postgres = OwnPostgres::start(free_address()?.port()).await?;
    for rounds in rounds(4)? {
        let db = postgres.database().await?;
        for careless in [
            "ALTER SYSTEM SET synchronous_commit = off",
            "SELECT pg_reload_conf()",
        ] {
            db.run(careless, &[]).await?;
        }
        let settings = Settings::new(&db.url())?;
        let mut stage = Stage::with(db, &settings).await?;
        for round in rounds {
            let mut typists = typists(&stage, round)?;
            let open = come(&mut typists).await?;
            let killed = watch::Sender::new(false);
            let lines = watch::Sender::new(0_u32);
            let typing = typists.iter_mut().zip(open).map(|(typist, mut open)| {
                let mut killed = killed.subscribe();
                let lines = &lines;
                async move {
                    while !*killed.borrow_and_update() {
                        typist.type_one(&mut open).await?;
                        lines.send_modify(|lines| *lines += 1);
                        open.listen(Duration::from_millis(25)).await?;
                        ensure!(open.gone.is_none(), "{:?}", open.gone);
                    }
                    // The last answers from before arrive. After that nothing is called saved.
                    open.listen(Duration::from_millis(100)).await?;
                    let unsettled = open.browser.unsettled();
                    typist.type_one(&mut open).await?;
                    open.listen(Duration::from_millis(100)).await?;
                    let now = open.browser.unsettled();
                    ensure!(now == unsettled + 1, "saved without Postgres");
                    Ok((typist, open))
                }
            });
            let kill = async {
                // After another number of lines each time, and while more of them come.
                let enough = 20 + round % 8 * 5;
                let mut typed = lines.subscribe();
                let typed = typed.wait_for(|lines| *lines >= enough).await;
                typed.map(drop).context("nobody types")?;
                postgres.kill().await?;
                killed.send_replace(true);
                Ok(())
            };
            let (open, ()) = tokio::try_join!(try_join_all(typing), kill)?;
            postgres.start_again().await?;
            for (typist, mut open) in open {
                open.saved().await?;
                ensure!(open.gone.is_none(), "{:?}", open.gone);
                typist.leave(open);
            }
            // Another server knows only what Postgres has.
            stage.server.kill().await?;
            stage.server = stage.server.settings().clone().start().await?;
            let checked = expect_all(&stage, &mut typists).await;
            checked.with_context(|| format!("round {round}"))?;
        }
        stage.end().await?;
    }
    Ok(())
}

/// Each time somebody types, the answer to the commit is lost: it may be stored, or not.
#[tokio::test]
async fn a_commit_without_an_answer_stores_each_line_once() -> Result<()> {
    let (stage, wire) = stage_with_wire().await?;
    let mut typists = typists(&stage, 0)?;
    for commit in [
        Commit::Lost,
        Commit::Unanswered,
        Commit::Lost,
        Commit::Unanswered,
    ] {
        let mut open = come(&mut typists).await?;
        // Of the room that stores what the first of them types now.
        let first = typists.first().zip(open.first());
        let line = first.map(|(typist, open)| typist.next_line(open));
        wire.set(commit.of(line.context("nobody types")?));
        for (typist, open) in typists.iter_mut().zip(&mut open) {
            typist.type_one(open).await?;
        }
        wire.has_failed().await?;
        for (typist, mut open) in typists.iter_mut().zip(open) {
            open.saved().await?;
            typist.leave(open);
        }
    }
    expect_all(&stage, &mut typists).await?;
    stage.end().await
}

/// She has the page open and her browser does nothing about it, as a laptop that sleeps. The server would put the
/// text back after ten seconds, and is killed before. The next one does.
#[tokio::test]
async fn text_that_was_deleted_unseen_comes_back_after_a_crash() -> Result<()> {
    let mut stage = Stage::new().await?;
    let page = at(&stage, stage.pages.root);
    let a = &stage.world.a;
    let mut ana = PageClient::open(page, &a.owner, Browser::new(1)?).await?;
    ana.write("known to both").await?;
    ana.saved().await?;
    let ben = PageClient::open(page, &a.member, Browser::new(2)?).await?;
    let mut away = ben.browser;
    drop(ben.stream);
    ana.browser.type_into_first("only hers, ")?;
    ana.send_all().await?;
    ana.saved().await?;
    away.delete_first()?;
    let mut ben = PageClient::open(page, &a.member, away).await?;
    ben.saved().await?;
    let notes = "SELECT client_id::text FROM page_doc_unseen";
    ensure!(
        stage.db.texts(notes, &[]).await?.len() == 1,
        "it was put back already"
    );
    stage.server.kill().await?;
    stage.server = stage.server.settings().clone().start().await?;
    until("it is on the page", async || {
        Ok(read(page, &a.owner).await? == ["only hers, "])
    })
    .await?;
    ensure!(
        stage.db.texts(notes, &[]).await?.is_empty(),
        "the note stays"
    );
    stage.end().await
}

/// The first server loses its connections without knowing why, and a second one starts. The first must not
/// write any more, and says so to whoever is still there.
#[tokio::test]
async fn a_server_that_was_replaced_stops_and_nothing_is_lost() -> Result<()> {
    let (mut stage, mut wire) = stage_with_wire().await?;
    let mut typists = typists(&stage, 0)?;
    let mut open = come(&mut typists).await?;
    wire.cut().await;
    let second = Settings::new(&stage.db.url())?.start().await?;
    for (typist, open) in typists.iter_mut().zip(&mut open) {
        typist.type_one(open).await?;
    }
    wire.mend().await?;
    for (typist, mut open) in typists.iter_mut().zip(open) {
        let end = open.end().await?;
        ensure!(end == Gone::Closed(1012), "{end:?}");
        typist.leave(open);
    }
    let ended = stage.server.ends().await?;
    ensure!(!ended.success(), "it ended as if all were well");
    let first = std::mem::replace(&mut stage.server, second);
    drop(first);
    expect_all(&stage, &mut typists).await?;
    stage.end().await
}

/// As in an update: the new one is started while the old one still runs.
#[tokio::test]
async fn a_second_server_waits_until_the_first_has_stopped() -> Result<()> {
    let mut stage = Stage::new().await?;
    let mut typists = typists(&stage, 0)?;
    let second = Settings::new(&stage.db.url())?.spawn()?;
    second.says("waiting for another server").await?;
    let mut open = typists[0].come().await?;
    typists[0].type_one(&mut open).await?;
    open.saved().await?;
    typists[0].leave(open);
    let address = second.settings().address();
    let first = std::mem::replace(&mut stage.server, second);
    first.stop().await?;
    until("the second one listens", async || {
        Ok(tokio::net::TcpStream::connect(address).await.is_ok())
    })
    .await?;
    expect_all(&stage, &mut typists).await?;
    stage.end().await
}
