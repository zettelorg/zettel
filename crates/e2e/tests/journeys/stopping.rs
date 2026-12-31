//! A server that is asked to stop, as `docker stop` does it.

use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, ensure};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;
use zettel_api::{PageId, UpdateWorkspace, WorkspaceEvent, WorkspaceSummary};
use zettel_e2e::{Rounds, Settings, Stage, rounds, typed, until};
use zettel_test_support::TestDb;

use crate::writing::{Fate, Writer, everybody_writes};

/// Holds the lock that every writer in a workspace needs, until the door of the test opens.
const HOLD: &str =
    "DO $$ BEGIN PERFORM 1 FROM workspaces FOR NO KEY UPDATE; PERFORM wait_at_door(); END $$";

#[tokio::test]
async fn a_change_that_has_begun_is_finished_and_answered() -> Result<()> {
    let mut stage = Stage::new().await?;
    let owner = stage.member(&stage.world.a.owner)?;
    let top = stage.pages.team.top();
    let address = stage.server.settings().address();
    stage.db.shut_door().await?;
    let hold = async { stage.db.run(HOLD, &[]).await.map(drop) };
    let write = async {
        stage.db.until_at_door(1).await?;
        Ok(owner.write_page(top, "In the last moment").await?)
    };
    let server = &mut stage.server;
    let stop = async {
        stage.db.until_waiting(1).await?;
        server.terminate()?;
        // Nobody new gets in, while the change is still waiting.
        until("closed", async || {
            Ok(TcpStream::connect(address).await.is_err())
        })
        .await?;
        stage.db.open_door().await?;
        server.ends().await
    };
    let ((), page, ended) = tokio::try_join!(hold, write, stop)?;
    assert!(ended.success(), "{ended}");

    stage.server = stage.server.settings().clone().start().await?;
    let tree = owner.tree().await?;
    let is_there = |page: PageId| tree.iter().any(|node| node.id == page);
    assert!(is_there(page));
    stage.end().await
}

#[tokio::test]
async fn whoever_has_the_page_open_is_told_and_nobody_is_waited_for() -> Result<()> {
    let mut stage = Stage::new().await?;
    let a = &stage.world.a;
    let mut awake = stage.member(&a.member)?.listen().await?;
    // This one never answers anything.
    let _asleep = stage.member(&a.guest)?.listen().await?;
    let owner = stage.member(&a.owner)?;
    let name = UpdateWorkspace {
        name: typed("The last thing that they hear")?,
    };
    let rename = owner.call("rename_workspace", &[]).body(&name);
    rename.get::<WorkspaceSummary>().await?;

    let before = Instant::now();
    stage.server.terminate()?;
    awake.hears(WorkspaceEvent::WorkspaceChanged).await?;
    awake.ends_with(1001).await?;
    let ended = stage.server.ends().await?;
    let took = before.elapsed();
    assert!(ended.success(), "{ended}");
    assert!(took < Duration::from_secs(3), "{took:?}");
    stage.db.close().await
}

/// Somebody is signed out while their laptop is closed. The goodbye waits for it, and the server does not.
#[tokio::test]
async fn a_goodbye_that_nobody_hears_does_not_keep_the_server() -> Result<()> {
    let mut stage = Stage::new().await?;
    let actor = &stage.world.a.member;
    let member = stage.member(actor)?;
    let _asleep = member.listen().await?;
    let mut awake = member.listen().await?;
    member
        .person()
        .call("end_current_session", &[])
        .done()
        .await?;
    awake.ends_with(4401).await?;
    let before = Instant::now();
    stage.server.terminate()?;
    let ended = stage.server.ends().await?;
    let took = before.elapsed();
    assert!(ended.success(), "{ended}");
    assert!(took < Duration::from_secs(3), "{took:?}");
    stage.db.close().await
}

#[tokio::test]
async fn in_the_middle_of_much_work_everything_that_is_stored_is_answered() -> Result<()> {
    for rounds in rounds(4)? {
        is_stopped(rounds).await?;
    }
    Ok(())
}

async fn is_stopped(rounds: Rounds) -> Result<()> {
    let mut stage = Stage::new().await?;
    let mut writers = Writer::several(&stage).await?;
    for round in rounds {
        let server = &mut stage.server;
        let stop = async || {
            server.terminate()?;
            let ended = server.ends().await?;
            ensure!(ended.success(), "{ended}");
            Ok(())
        };
        writers = everybody_writes(&stage.db, writers, round, stop).await?;
        for writer in &mut writers {
            let fate = writer.compare(&stage.db).await?;
            ensure!(fate != Some(Fate::Stored), "nobody was told: {writer:?}");
        }
        stage.server = stage.server.settings().clone().start().await?;
    }
    stage.end().await
}

/// Somebody has sent half a request, and nothing since. Whoever runs the server kills it if it does not
/// stop within 10 seconds, and that could cut off a commit.
#[tokio::test]
async fn half_a_request_does_not_keep_the_server_from_stopping() -> Result<()> {
    let db = TestDb::new().await?;
    let server = Settings::new(&db.url())?.start().await?;
    let address = server.settings().address();
    let mut half = TcpStream::connect(address).await?;
    half.write_all(b"GET / HTTP/1.1\r\nHost: x\r\n").await?;
    // It speaks no HTTP/2, which has no limit for a client that says hello and then nothing.
    let mut http2 = TcpStream::connect(address).await?;
    let preface = b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n\0\0\0\x04\0\0\0\0\0";
    http2.write_all(preface).await?;
    let mut answer = Vec::new();
    let closed = http2.read_to_end(&mut answer);
    // Closed or reset: both end it.
    let _ = tokio::time::timeout(Duration::from_secs(5), closed)
        .await
        .context("it speaks HTTP/2")?;
    server.stop().await?;
    db.close().await
}

/// The server is told to stop before it listens, while it waits for the database.
#[tokio::test]
async fn a_server_that_is_still_starting_stops_as_cleanly() -> Result<()> {
    let db = TestDb::new().await?;
    let hold =
        "DO $$ BEGIN PERFORM 1 FROM instance_settings FOR UPDATE; PERFORM wait_at_door(); END $$";
    let settings = Settings::new(&db.url())?;
    db.shut_door().await?;
    let stop = async {
        db.until_at_door(1).await?;
        let mut server = settings.spawn()?;
        db.until_waiting(1).await?;
        server.terminate()?;
        let ended = server.ends().await?;
        db.open_door().await?;
        anyhow::Ok(ended)
    };
    let (_, ended) = tokio::try_join!(db.run(hold, &[]), stop)?;
    assert!(ended.success(), "{ended}");
    db.close().await
}

/// Whatever reads its log has gone before it: a pipe that was closed, or the log driver of a container that ends. It
/// still saves what it was given, and ends as if somebody had read all of it.
#[tokio::test]
async fn a_server_whose_log_nobody_reads_goes_on_and_stops_as_cleanly() -> Result<()> {
    let mut stage = Stage::new().await?;
    let owner = stage.member(&stage.world.a.owner)?;
    let top = stage.pages.team.top();
    stage.server.stop_reading().await;
    let page = owner.write_page(top, "Nobody reads the log").await?;
    // Whoever is connected gives it more to say while it stops.
    let _listens = owner.listen().await?;
    stage.server.terminate()?;
    let ended = stage.server.ends().await?;
    ensure!(ended.success(), "{ended}");

    stage.server = stage.server.settings().clone().start().await?;
    let tree = owner.tree().await?;
    ensure!(tree.iter().any(|node| node.id == page), "it is not saved");
    stage.end().await
}
