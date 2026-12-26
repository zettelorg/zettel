//! A second server on the same database, as somebody has who starts the new version before the old one has
//! stopped.
//!
//! It is not offered, and nothing prevents it. Data stays right, because Postgres orders the changes. What
//! one server says to open pages is only what happened on that one.

use anyhow::Result;
use zettel_api::{ApiErrorCode, SetupToken, WorkspaceEvent};
use zettel_e2e::{Settings, Stage, refused, rounds};
use zettel_test_support::TestDb;

use crate::writing::{Writer, everybody_writes};

/// The first server and a second one, with the same people.
async fn stage() -> Result<(Stage, zettel_e2e::Server)> {
    let stage = Stage::new().await?;
    let second = Settings::new(&stage.db.url())?.start().await?;
    Ok((stage, second))
}

#[tokio::test]
async fn both_know_the_same_and_each_tells_of_its_own_changes() -> Result<()> {
    let (stage, second) = stage().await?;
    let actor = &stage.world.a.member;
    let here = stage.member(actor)?;
    let there = stage.member_at(second.url(), actor)?;
    let (mut heard_here, mut heard_there) = (here.listen().await?, there.listen().await?);
    let top = stage.pages.team.top();
    let first = here.write_page(top, "Written here").await?;
    let last = there.write_page(top, "Written there").await?;
    assert_eq!(here.titles().await?, there.titles().await?);
    // Each heard of one, so a page that is open at the other server shows the old state until it asks.
    for (heard, page) in [(&mut heard_here, first), (&mut heard_there, last)] {
        let page_ids = vec![page];
        heard
            .hears(WorkspaceEvent::PagesChanged { page_ids })
            .await?;
    }

    // Signed out at one is signed out at both, for whatever is asked from now on.
    here.person()
        .call("end_current_session", &[])
        .done()
        .await?;
    heard_here.ends_with(4401).await?;
    drop(heard_here);
    let out = refused(there.tree().await)?;
    assert_eq!(out, ApiErrorCode::Unauthenticated);
    assert_eq!(there.open_socket().await?.err(), Some(401));
    second.stop().await?;
    stage.end().await
}

#[tokio::test]
async fn one_may_die_while_both_are_written_to() -> Result<()> {
    for rounds in rounds(3)? {
        loses_one_of_two(rounds).await?;
    }
    Ok(())
}

async fn loses_one_of_two(rounds: Vec<u32>) -> Result<()> {
    let (mut stage, second) = stage().await?;
    // Two of the five write at the second server.
    let mut writers = Writer::several_at(&stage, &[stage.server.url(), second.url()]).await?;
    for round in rounds {
        let server = &mut stage.server;
        let kill = async || server.kill().await;
        writers = everybody_writes(&stage.db, writers, round, kill).await?;
        for writer in &mut writers {
            writer.compare(&stage.db).await?;
        }
        stage.server = stage.server.settings().clone().start().await?;
        stage.expect_sound_tree().await?;
        for writer in &writers {
            writer.read().await?;
        }
    }
    second.stop().await?;
    stage.end().await
}

/// Whoever starts a second one on an empty database has to use the link of that.
#[tokio::test]
async fn the_link_of_the_last_one_that_was_started_counts() -> Result<()> {
    let db = TestDb::left_at(None).await?;
    let (first, second) = (Settings::new(&db.url())?, Settings::new(&db.url())?);
    // Both find an empty database, and one of them makes the tables.
    let (first, second) = tokio::try_join!(first.start(), second.start())?;
    let counts = "SELECT 'it does' FROM instance_settings
                   WHERE setup_token_sha256 = sha256(convert_to($1, 'UTF8'))";
    let mut good = Vec::new();
    for server in [&first, &second] {
        let token: SetupToken = server.setup_token().await?;
        good.extend(db.texts(counts, &[token.expose()]).await?);
    }
    assert_eq!(good.len(), 1);
    let third = Settings::new(&db.url())?.start().await?;
    let token = third.setup_token().await?;
    assert_eq!(db.texts(counts, &[token.expose()]).await?.len(), 1);
    for server in [first, second, third] {
        server.stop().await?;
    }
    db.close().await
}
