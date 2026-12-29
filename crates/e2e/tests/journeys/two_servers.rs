//! A second server on the same database, as somebody has who starts the new version before the old one has
//! stopped, or starts it twice by mistake.
//!
//! Only one may run: two would overwrite what people type. So the second one waits for the first to end, and
//! gives up if it does not.

use anyhow::{Context as _, Result};
use zettel_api::SetupToken;
use zettel_e2e::{Rounds, Settings, Stage, rounds};
use zettel_test_support::TestDb;

use crate::writing::{Writer, everybody_writes};

#[tokio::test]
async fn whoever_starts_a_second_one_is_told_and_the_first_goes_on() -> Result<()> {
    let stage = Stage::new().await?;
    let owner = stage.member(&stage.world.a.owner)?;
    let mut second = Settings::new(&stage.db.url())?.spawn()?;
    second.says("waiting for another server").await?;
    second.says("another Zettel server is running").await?;
    assert!(!second.ends().await?.success());
    let log = second.log();
    let said = log.lines().find(|line| line.starts_with("Error: "));
    let reference = include_str!("../../../../docs/configuration.md");
    assert!(reference.contains(said.context("no reason")?), "{log}");
    owner
        .write_page(stage.pages.team.top(), "Still here")
        .await?;
    stage.end().await
}

/// It is there already and waits. When the first one dies, nobody has to do anything.
#[tokio::test]
async fn the_next_one_takes_over_from_one_that_dies() -> Result<()> {
    for rounds in rounds(3)? {
        dies_with_another_waiting(rounds).await?;
    }
    Ok(())
}

async fn dies_with_another_waiting(rounds: Rounds) -> Result<()> {
    let mut stage = Stage::new().await?;
    let mut writers = Writer::several(&stage).await?;
    for round in rounds {
        // At the same address: it is free when the first one is gone.
        let next = stage.server.settings().clone().spawn()?;
        let server = &mut stage.server;
        let kill = async || server.kill().await;
        writers = everybody_writes(&stage.db, writers, round, kill).await?;
        for writer in &mut writers {
            writer.compare(&stage.db).await?;
        }
        next.says("listening addr=").await?;
        stage.server = next;
        stage.expect_sound_tree().await?;
        for writer in &writers {
            let read = writer.read().await;
            read.with_context(|| format!("round {round}"))?;
        }
    }
    stage.end().await
}

/// Both find an empty database, and the first of them makes the tables.
#[tokio::test]
async fn the_link_of_the_last_one_that_was_started_counts() -> Result<()> {
    let db = TestDb::left_at(None).await?;
    let counts = "SELECT 'it does' FROM instance_settings
                   WHERE setup_token_sha256 = sha256(convert_to($1, 'UTF8'))";
    let (first, second) = (Settings::new(&db.url())?, Settings::new(&db.url())?);
    let (first, second) = (first.spawn()?, second.spawn()?);
    // Whichever of them is first.
    let (first, second) = tokio::select! {
        said = first.says("listening addr=") => { said?; (first, second) }
        said = second.says("listening addr=") => { said?; (second, first) }
    };
    let old: SetupToken = first.setup_token().await?;
    assert_eq!(db.texts(counts, &[old.expose()]).await?.len(), 1);
    first.stop().await?;
    let new = second.setup_token().await?;
    for (token, is_good) in [(old, 0), (new, 1)] {
        assert_eq!(db.texts(counts, &[token.expose()]).await?.len(), is_good);
    }
    second.says("listening addr=").await?;
    second.stop().await?;
    db.close().await
}
