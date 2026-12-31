use std::task::Poll;
use std::time::Duration;

use anyhow::{Result, anyhow};
use zettel_api::{NewPlace, PageDraft, PageId, PageTitle};
use zettel_db::Db;
use zettel_test_support::until_equal;

use super::super::shared::{PATIENCE, Patience};
use super::super::testing::{Stage, query};
use super::*;

/// A server on which a search waits so long for its own.
async fn waiting(own: Duration) -> Result<Stage> {
    Stage::with(None, Patience { own, ..PATIENCE }).await
}

async fn make(db: &Db, who: &Scope, stage: &Stage, title: &str) -> Result<PageId> {
    let new = PageDraft {
        place: NewPlace::last_in(stage.pages.team.top()),
        title: PageTitle::try_from(title.to_owned())?,
        icon: None,
        markdown: None,
        tags: Vec::new(),
    };
    Ok(db.create_page(who, &new).await?.node.id)
}

/// Without waiting for the index in between, as a program does that looks for what it has just made.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn whoever_makes_a_page_finds_it_with_the_next_search() -> Result<()> {
    let stage = waiting(Duration::from_mins(5)).await?;
    let member = stage.scope(&stage.world.a.member).await?;
    // The first of them opens the index, and the others are there while it is used.
    for title in ["Harbour", "Lighthouse", "Zinnia"] {
        make(stage.db(), &member, &stage, title).await?;
        assert_eq!(stage.titles(&member, title).await?, [title]);
    }
    stage.close().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_whoever_made_a_page_waits_and_is_told_that_it_is_missing() -> Result<()> {
    let stage = waiting(Duration::ZERO).await?;
    let member = stage.scope(&stage.world.a.member).await?;
    let owner = stage.scope(&stage.world.a.owner).await?;
    stage.settle().await?;
    let stopped = stage.stopped().await?;
    make(stage.db(), &member, &stage, "Harbour").await?;
    let ask = async |who| {
        let answer = stage.ask(who, query("harbour")).await;
        let answer = answer.map_err(|error| anyhow!("{error:?}"))?;
        anyhow::Ok((answer.items.len(), answer.index))
    };
    assert_eq!(ask(&member).await?, (0, IndexState::Building));
    // The others are told nothing of it, as of any page of the last moment.
    assert_eq!(ask(&owner).await?, (0, IndexState::Ready));
    drop(stopped);
    stage.settle().await?;
    until_equal("it is there", &(1, IndexState::Ready), async || {
        ask(&member).await
    })
    .await?;
    stage.close().await
}

/// What there is cannot be read or written. Whoever searches is told so, and not only after a while.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nobody_waits_while_there_is_no_search() -> Result<()> {
    let stage = waiting(Duration::from_mins(5)).await?;
    let member = stage.scope(&stage.world.a.member).await?;
    stage.settle().await?;
    let stopped = stage.stopped().await?;
    make(stage.db(), &member, &stage, "Harbour").await?;
    let desk = stage.search().desk(stage.workspace());
    let mut search = Box::pin(wait(stage.search(), &member));
    let own = loop {
        // Again each time: the keeper may just have said that the last thing went well.
        desk.is_in_trouble(true, false);
        if let Poll::Ready(own) = futures_util::poll!(&mut search) {
            break own?;
        }
        tokio::task::yield_now().await;
    };
    drop(search);
    assert_eq!(own, OwnChanges::Missing);
    assert_eq!(desk.hurried(), 0);
    drop(stopped);
    stage.close().await
}

/// Whoever is gone has no pages read before those of others any more.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_search_that_is_given_up_leaves_nothing_behind() -> Result<()> {
    let stage = waiting(Duration::from_mins(5)).await?;
    let member = stage.scope(&stage.world.a.member).await?;
    stage.settle().await?;
    let stopped = stage.stopped().await?;
    make(stage.db(), &member, &stage, "Harbour").await?;
    let desk = stage.search().desk(stage.workspace());
    {
        let mut search = Box::pin(wait(stage.search(), &member));
        // The database is asked first, and then it waits.
        while desk.hurried() == 0 {
            assert!(futures_util::poll!(&mut search).is_pending());
            tokio::task::yield_now().await;
        }
    }
    assert_eq!(desk.hurried(), 0);
    drop(stopped);
    stage.close().await
}
