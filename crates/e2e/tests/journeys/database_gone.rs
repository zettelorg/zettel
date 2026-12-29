//! Postgres goes away and comes back, while the server goes on running.

use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, ensure};
use zettel_api::{ApiErrorCode, Health, HealthStatus, TokenScope, WorkspaceEvent};
use zettel_e2e::{Commit, Fault, Person, Rounds, Settings, Stage, Wire, refused, rounds, until};
use zettel_test_support::TestDb;

use crate::writing::{Fate, Writer, everybody_writes};

/// A server that reaches Postgres by way of the wire.
async fn stage() -> Result<(Stage, Wire)> {
    let db = TestDb::new().await?;
    let wire = Wire::to(db.server()).await?;
    let settings = Settings::new(&db.url_through(wire.address()))?;
    Ok((Stage::with(db, &settings).await?, wire))
}

/// Without anybody doing anything about it.
async fn recovers(stage: &Stage) -> Result<()> {
    let stranger = Person::stranger(stage.server.url())?;
    until("it is ready again", async || {
        let ready = stranger.call("get_readiness", &[]);
        Ok(ready.get::<Health>().await.is_ok())
    })
    .await
}

async fn is_stored(stage: &Stage, title: &str) -> Result<bool> {
    let sql = "SELECT title FROM pages WHERE title = $1";
    Ok(!stage.db.texts(sql, &[title]).await?.is_empty())
}

#[tokio::test]
async fn without_postgres_everything_is_refused_and_then_goes_on() -> Result<()> {
    let (stage, mut wire) = stage().await?;
    let (owner, top) = (stage.member(&stage.world.a.owner)?, stage.pages.team.top());
    let member = stage.member(&stage.world.a.member)?;
    let mut socket = member.listen().await?;
    owner.tree().await?;

    wire.cut().await;
    let monitor = Person::stranger(stage.server.url())?;
    let begin = Instant::now();
    let (written, read, socket_too, health, ready) = tokio::join!(
        owner.write_page(top, "Too bad"),
        member.tree(),
        member.open_socket(),
        monitor.call("get_health", &[]).get::<Health>(),
        monitor.call("get_readiness", &[]).get::<Health>()
    );
    let took = begin.elapsed();
    assert_eq!(refused(written)?, ApiErrorCode::Unavailable);
    assert_eq!(refused(read)?, ApiErrorCode::Unavailable);
    assert_eq!(socket_too?.err(), Some(503));
    // It is the database that is ill, and not the server: nobody is to start that again.
    assert_eq!(health?.status, HealthStatus::Degraded);
    assert_eq!(refused(ready)?, ApiErrorCode::Unavailable);
    assert!(took < Duration::from_secs(10), "{took:?}");

    wire.mend().await?;
    recovers(&stage).await?;
    assert!(!is_stored(&stage, "Too bad").await?);
    let page = owner.write_page(top, "At last").await?;
    let event = WorkspaceEvent::PagesChanged {
        page_ids: vec![page],
    };
    socket.hears(event).await?;
    stage.end().await
}

#[tokio::test]
async fn whether_a_lost_commit_was_stored_is_not_claimed_to_be_known() -> Result<()> {
    let (stage, wire) = stage().await?;
    let (owner, top) = (stage.member(&stage.world.a.owner)?, stage.pages.team.top());
    for (commit, title, is_kept) in [
        (Commit::Lost, "Lost on the way", false),
        (Commit::Unanswered, "Stored", true),
    ] {
        let mut socket = owner.listen().await?;
        wire.set(commit.of(title));
        let written = refused(owner.write_page(top, title).await);
        assert_eq!(written?, ApiErrorCode::OutcomeUnknown, "{title}");
        // Everybody looks again, because there may be something new.
        socket.hears(WorkspaceEvent::Resync).await?;
        assert_eq!(is_stored(&stage, title).await?, is_kept, "{title}");
        let titles = owner.titles().await?;
        assert_eq!(titles.contains(&title.to_owned()), is_kept, "{title}");
        owner.write_page(top, "The next one").await?;
    }
    stage.end().await
}

/// This server has never seen them: it was started a moment ago, and everybody comes back.
#[tokio::test]
async fn somebody_new_does_not_wait_twice_for_a_database_that_is_gone() -> Result<()> {
    let (stage, mut wire) = stage().await?;
    let a = &stage.world.a;
    let browser = stage.member(&a.owner)?;
    let secret = a.api_token(&stage.db, &a.admin, TokenScope::Full).await?;
    let program = Person::program(stage.server.url(), &secret)?.member_of(a.id);
    let monitor = Person::signed_in(stage.server.url(), &a.member)?;
    wire.cut().await;
    let took = async |asked: &mut (dyn Future<Output = Result<ApiErrorCode>> + Unpin)| {
        let begin = Instant::now();
        assert_eq!(asked.await?, ApiErrorCode::Unavailable);
        anyhow::Ok(begin.elapsed())
    };
    let top = stage.pages.team.top();
    let mut write = Box::pin(async { refused(browser.write_page(top, "Hello?").await) });
    let mut read = Box::pin(async { refused(program.tree().await) });
    let mut watch = Box::pin(async {
        let ready = monitor.call("get_readiness", &[]);
        refused(ready.get::<Health>().await)
    });
    let (write, read, watch) =
        tokio::try_join!(took(&mut write), took(&mut read), took(&mut watch))?;
    // A connection may take 5 seconds, and whoever watches the server hears after 2.
    for (took, limit) in [(write, 8), (read, 8), (watch, 4)] {
        assert!(took < Duration::from_secs(limit), "{took:?}");
    }
    wire.mend().await?;
    recovers(&stage).await?;
    stage.end().await
}

/// Whatever a change consists of, its line in the audit log included. A thread of comments about words is
/// there once its words are marked: one whose rows alone were written is not, however that went.
#[tokio::test]
async fn every_kind_of_change_is_stored_as_a_whole_or_not_at_all() -> Result<()> {
    let (stage, wire) = stage().await?;
    let mut writers = Writer::several(&stage).await?;
    // The first one's changes are made by an AI assistant, and those of the second at a browser.
    for writer in &mut writers[..2] {
        for (commit, expected) in [
            (Commit::Lost, Fate::Undone),
            (Commit::Unanswered, Fate::Stored),
        ] {
            let lose = |theirs: &[u8]| wire.set(commit.of(theirs));
            let fates = writer.lose_every_answer(&stage.db, lose).await?;
            ensure!(fates.iter().all(|fate| *fate == expected), "{fates:?}");
            let on_words = writer.lose_a_thread_on_words(&stage.db, lose).await?;
            ensure!(on_words == [Fate::Undone, expected], "{on_words:?}");
        }
    }
    stage.end().await
}

/// No packet comes back, not even one that says that nobody is there.
#[tokio::test]
async fn a_postgres_that_says_nothing_does_not_hold_the_server_up_for_ever() -> Result<()> {
    let (stage, wire) = stage().await?;
    let (owner, top) = (stage.member(&stage.world.a.owner)?, stage.pages.team.top());
    owner.tree().await?;
    wire.set(Fault::Silent);
    let begin = Instant::now();
    let ready = owner.person().call("get_readiness", &[]);
    let (ready, written) = tokio::join!(ready.get::<Health>(), owner.write_page(top, "Hello?"));
    let took = begin.elapsed();
    assert_eq!(refused(ready)?, ApiErrorCode::Unavailable);
    assert_eq!(refused(written)?, ApiErrorCode::Unavailable);
    assert!(took < Duration::from_secs(15), "{took:?}");
    wire.set(Fault::None);
    recovers(&stage).await?;
    assert!(!is_stored(&stage, "Hello?").await?);
    owner.write_page(top, "Hello").await?;
    stage.end().await
}

/// Ends every connection of the server at once, as Postgres does when it is stopped.
const TERMINATE: &str = "SELECT pg_terminate_backend(pid)::text FROM pg_stat_activity
    WHERE datname = current_database() AND pid <> pg_backend_pid() AND application_name = 'zettel-e2e'";

#[tokio::test]
async fn in_the_middle_of_much_work_no_answer_is_wrong() -> Result<()> {
    for rounds in rounds(8)? {
        loses_postgres(rounds).await?;
    }
    Ok(())
}

async fn loses_postgres(rounds: Rounds) -> Result<()> {
    let db = TestDb::new().await?;
    let mut wire = Wire::to(db.server()).await?;
    let url = format!(
        "{}&application_name=zettel-e2e",
        db.url_through(wire.address())
    );
    let stage = Stage::with(db, &Settings::new(&url)?).await?;
    let mut writers = Writer::several(&stage).await?;
    for round in rounds {
        let fails = async || {
            match round % 4 {
                0 => {
                    wire.cut().await;
                    wire.mend().await?;
                }
                1 => {
                    let ended = stage.db.texts(TERMINATE, &[]).await?;
                    ensure!(!ended.is_empty(), "there was no connection");
                }
                2 => {
                    wire.set(Commit::Lost.of_anybody());
                    wire.has_failed().await?;
                }
                _ => {
                    wire.set(Commit::Unanswered.of_anybody());
                    wire.has_failed().await?;
                }
            }
            recovers(&stage).await
        };
        let written = async {
            let others = std::mem::take(&mut writers);
            writers = everybody_writes(&stage.db, others, round, fails).await?;
            stage.expect_sound_tree().await?;
            for writer in &mut writers {
                writer.compare(&stage.db).await?;
                writer.read().await?;
            }
            anyhow::Ok(())
        };
        written.await.with_context(|| format!("round {round}"))?;
    }
    stage.end().await
}
