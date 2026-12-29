//! A second server on the same database, as somebody has who starts the new version before the old one has
//! stopped, or starts it twice by mistake.
//!
//! Only one may run: two would overwrite what people type. So the second one waits for the first to end, and
//! gives up if it does not.

use anyhow::{Context as _, Result};
use zettel_api::SetupToken;
use zettel_e2e::{Rounds, Settings, Stage, rounds};
use zettel_test_support::{TestDb, migrations};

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

/// How many migrations are applied, and which start of a server may write.
const TABLES_AND_WRITER: &str =
    "SELECT (SELECT count(*) FROM _sqlx_migrations) || ' applied, and may write: ' ||
                                        (SELECT epoch::text FROM server_writer)";

/// `zettel migrate` changes the tables, as the start of a server does. So it asks for the same lock, waits as
/// long, and is told in words of its own.
#[tokio::test]
async fn whoever_migrates_beside_a_server_is_told_and_changes_nothing() -> Result<()> {
    let stage = Stage::new().await?;
    let owner = stage.member(&stage.world.a.owner)?;
    let before = stage.db.texts(TABLES_AND_WRITER, &[]).await?;
    let settings = Settings::new(&stage.db.url())?;
    let mut migrating = settings.begin(&["migrate"])?;
    migrating.says("waiting for another server").await?;
    migrating.says("a Zettel server is running").await?;
    assert_eq!(migrating.ends().await?.code(), Some(1));
    let log = migrating.log();
    let said = log.lines().find(|line| line.starts_with("Error: "));
    let reference = include_str!("../../../../docs/configuration.md");
    assert!(reference.contains(said.context("no reason")?), "{log}");
    assert!(
        log.contains("Stop the server first") && !log.contains("up to date."),
        "{log}"
    );
    assert_eq!(stage.db.texts(TABLES_AND_WRITER, &[]).await?, before);
    // The server has noticed nothing.
    owner
        .write_page(stage.pages.team.top(), "Still here")
        .await?;

    // Once the server has stopped, the same command goes through. Nothing is to apply here, so it changes no
    // row either: a backup that is looked at in a database of its own stays the backup.
    let Stage { server, db, .. } = stage;
    server.stop().await?;
    let migrated = settings.run(&["migrate"]).await?;
    assert_eq!(migrated.code, 0, "{migrated:?}");
    assert_eq!(migrated.printed(), "The database is up to date.\n");
    assert_eq!(db.texts(TABLES_AND_WRITER, &[]).await?, before);
    // The lock is free again: a server starts at once.
    let next = settings.start().await?;
    next.stop().await?;
    db.close().await
}

/// A database of the version before has something to apply. Then whoever started before may not write any
/// more: a new start is written down before the first table changes, as when a server starts.
#[tokio::test]
async fn whoever_migrates_an_older_database_writes_down_a_new_start() -> Result<()> {
    let versions: Vec<i64> = migrations().map(|(version, _)| version).collect();
    let [.., before, _] = &versions[..] else {
        anyhow::bail!("there is no version before this one");
    };
    let db = TestDb::left_at(Some(*before)).await?;
    let nobody = "SELECT count(*)::text FROM server_writer";
    assert_eq!(db.texts(nobody, &[]).await?, [Some("0".to_owned())]);
    let settings = Settings::new(&db.url())?;
    let migrated = settings.run(&["migrate"]).await?;
    assert_eq!(migrated.code, 0, "{migrated:?}");
    assert_eq!(migrated.printed(), "The database is up to date.\n");
    let after = db.texts(TABLES_AND_WRITER, &[]).await?;
    let begins = format!("{} applied, and may write: ", versions.len());
    let after = after.first().and_then(Option::as_deref);
    assert!(after.is_some_and(|it| it.starts_with(&begins)), "{after:?}");
    // Run once more, it finds nothing to do and leaves that start as it is.
    let again = settings.run(&["migrate"]).await?;
    assert_eq!(again.code, 0, "{again:?}");
    let kept = db.texts(TABLES_AND_WRITER, &[]).await?;
    assert_eq!(kept.first().and_then(Option::as_deref), after);
    db.close().await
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
