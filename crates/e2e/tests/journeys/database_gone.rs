//! Postgres goes away and comes back, while the server goes on running.

use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, ensure};
use serde_json::json;
use zettel_api::{
    AiConversation, AiConversationList, AiTurnNow, AiTurnState, ApiErrorCode, Health, HealthStatus,
    PageId, TokenScope, WorkspaceEvent,
};
use zettel_e2e::{
    Commit, Fault, Person, Rounds, Settings, Stage, Wire, free_address, refused, rounds, until,
};
use zettel_test_support::fixtures::AssistantWorld;
use zettel_test_support::{OwnPostgres, TestDb};

use crate::typing::at;
use crate::typing::typist::read;
use crate::writing::{Fate, Writer, everybody_writes};

/// A server that reaches Postgres by way of the wire.
async fn stage() -> Result<(Stage, Wire)> {
    let db = TestDb::new().await?;
    let wire = Wire::to(db.server()).await?;
    let settings = Settings::new(&db.url_through(wire.address()))?;
    Ok((Stage::with(db, &settings).await?, wire))
}

/// Whether somebody has opened the page before.
async fn has_document(stage: &Stage, page: PageId) -> Result<bool> {
    let sql = "SELECT 'yes' FROM page_doc WHERE page_id = $1::uuid";
    let found = stage.db.texts(sql, &[&page.0.to_string()]).await?;
    Ok(!found.is_empty())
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

/// The question is stored, and the server never heard that it is. So nobody answers it, and its person asks again at once.
#[tokio::test]
async fn a_question_whose_commit_was_not_answered_keeps_nobody_from_asking_again() -> Result<()> {
    let (stage, wire) = stage().await?;
    let a = &stage.world.a;
    let assistant = AssistantWorld::create(&stage.db, a).await?;
    AssistantWorld::open(&stage.db, stage.pages.team.id).await?;
    assistant.agree(&stage.db, a, &a.member).await?;
    let member = stage.member(&a.member)?;
    let talk = member.call("create_assistant_conversation", &[]);
    let talk: AiConversation = talk.body(&json!({ "title": "Rent" })).get().await?;
    let ask = async |question: &str| {
        let ask = member.call("start_assistant_turn", &[&talk.id]);
        ask.body(&json!({ "question": question }))
            .get::<AiTurnNow>()
            .await
    };
    for question in ["When is the rent due?", "And the deposit?"] {
        wire.set(Commit::Unanswered.of(question));
        let asked = refused(ask(question).await)?;
        assert_eq!(asked, ApiErrorCode::OutcomeUnknown, "{question}");
        recovers(&stage).await?;
        let list = member.call("list_assistant_conversations", &[]);
        let running = list.get::<AiConversationList>().await?.running;
        let running = running.context("it is not stored")?.turn_id;
        if question == "When is the rent due?" {
            let read = member.call("get_assistant_turn", &[&talk.id, &running]);
            let read: AiTurnNow = read.get().await?;
            assert_eq!(read.turn.state, AiTurnState::Interrupted);
        }
        // Nobody is at the address of the provider, so this one ends by itself.
        let next = ask("Once more?").await?.turn.id;
        until("it has ended", async || {
            let read = member.call("get_assistant_turn", &[&talk.id, &next]);
            let read: AiTurnNow = read.get().await?;
            Ok(read.turn.state != AiTurnState::Running)
        })
        .await?;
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

/// Who makes the changes: the first of [`Writer::several`] has an AI assistant do it, and the second is at a browser.
#[derive(Debug, Clone, Copy)]
enum By {
    Assistant,
    Browser,
}

/// What becomes of a change whose `COMMIT` ends like this.
fn becomes(commit: Commit) -> Fate {
    match commit {
        Commit::Lost => Fate::Undone,
        Commit::Unanswered => Fate::Stored,
    }
}

/// A server of their own for one writer, whose `COMMIT`s the wire can lose.
async fn alone(by: By) -> Result<(Stage, Wire, Writer)> {
    let (stage, wire) = stage().await?;
    let mut writers = Writer::several(&stage).await?.into_iter();
    let writer = match by {
        By::Assistant => writers.next(),
        By::Browser => writers.nth(1),
    };
    Ok((stage, wire, writer.context("nobody writes")?))
}

/// Whatever a change consists of, its line in the audit log included.
async fn is_whole_or_not_at_all(by: By, commit: Commit) -> Result<()> {
    let (stage, wire, mut writer) = alone(by).await?;
    let fates = writer.lose_every_answer(&stage.db, (&wire, commit)).await?;
    let expected = becomes(commit);
    ensure!(fates.iter().all(|fate| *fate == expected), "{fates:?}");
    stage.end().await
}

// Several tests, because the server waits a moment before it makes the change of an assistant again, each time.
#[tokio::test]
async fn every_change_of_an_assistant_is_undone_as_a_whole_or_made_again() -> Result<()> {
    is_whole_or_not_at_all(By::Assistant, Commit::Lost).await
}

#[tokio::test]
async fn every_change_of_an_assistant_is_stored_as_a_whole_and_once() -> Result<()> {
    is_whole_or_not_at_all(By::Assistant, Commit::Unanswered).await
}

#[tokio::test]
async fn every_kind_of_change_is_undone_as_a_whole() -> Result<()> {
    is_whole_or_not_at_all(By::Browser, Commit::Lost).await
}

#[tokio::test]
async fn every_kind_of_change_is_stored_as_a_whole() -> Result<()> {
    is_whole_or_not_at_all(By::Browser, Commit::Unanswered).await
}

/// A thread of comments about words is there once its words are marked: one whose rows alone were written is not,
/// however that went. For both writers at once: a server looks for the mark that a thread has left after some seconds.
async fn a_thread_is_there_with_its_words(commit: Commit) -> Result<()> {
    let of = async |by| {
        let (stage, wire, mut writer) = alone(by).await?;
        let lose = |theirs: &[u8]| wire.set(commit.of(theirs));
        let on_words = writer.lose_a_thread_on_words(&stage.db, lose).await?;
        ensure!(
            on_words == [Fate::Undone, becomes(commit)],
            "{by:?}: {on_words:?}"
        );
        stage.end().await
    };
    tokio::try_join!(Box::pin(of(By::Assistant)), Box::pin(of(By::Browser)))?;
    Ok(())
}

#[tokio::test]
async fn a_thread_on_words_that_was_lost_is_not_there() -> Result<()> {
    a_thread_is_there_with_its_words(Commit::Lost).await
}

#[tokio::test]
async fn a_thread_on_words_that_was_not_answered_ends_with_its_mark() -> Result<()> {
    a_thread_is_there_with_its_words(Commit::Unanswered).await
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

/// After a power cut the server is there first. It must not have to be started again until the time is right.
#[tokio::test]
async fn a_server_that_is_started_before_postgres_waits_for_it() -> Result<()> {
    let db = TestDb::new().await?;
    let mut wire = Wire::to(db.server()).await?;
    wire.cut().await;
    let settings = Settings::new(&db.url_through(wire.address()))?;
    let server = settings.spawn()?;
    server
        .says("waiting for Postgres: nothing answers at")
        .await?;
    wire.mend().await?;
    server.says("listening addr=").await?;
    let stranger = Person::stranger(server.url())?;
    let ready = stranger.call("get_readiness", &[]).get::<Health>().await?;
    assert_eq!(ready.status, HealthStatus::Ok);
    server.stop().await?;
    db.close().await
}

/// As after a failover: the address leads to a server that answers everything and takes no change. One that was
/// connected to it before must not stay there.
#[tokio::test]
async fn a_postgres_that_takes_no_changes_counts_as_gone() -> Result<()> {
    let db = TestDb::new().await?;
    let url = format!("{}&application_name=zettel-e2e", db.url());
    let stage = Stage::with(db, &Settings::new(&url)?).await?;
    let (owner, top) = (stage.member(&stage.world.a.owner)?, stage.pages.team.top());
    owner.write_page(top, "Before").await?;
    let replaced = "DO $$ BEGIN EXECUTE format(
        'ALTER DATABASE %I SET default_transaction_read_only = on', current_database()); END $$";
    stage.db.run(replaced, &[]).await?;
    let ended = stage.db.texts(TERMINATE, &[]).await?;
    ensure!(!ended.is_empty(), "there was no connection");
    let written = refused(owner.write_page(top, "Nowhere").await);
    assert_eq!(written?, ApiErrorCode::Unavailable);
    let stranger = Person::stranger(stage.server.url())?;
    let ready = stranger.call("get_readiness", &[]).get::<Health>().await;
    assert_eq!(refused(ready)?, ApiErrorCode::Unavailable);

    let found = "DO $$ BEGIN EXECUTE format(
        'ALTER DATABASE %I RESET default_transaction_read_only', current_database()); END $$";
    stage.db.run(found, &[]).await?;
    recovers(&stage).await?;
    owner.write_page(top, "After").await?;
    assert!(!is_stored(&stage, "Nowhere").await?);
    stage.end().await
}

/// Postgres has the change and waits for its copies on other machines, which are away. Until they have it, it could be
/// lost with this one, so nobody is told that it is saved.
///
/// This needs Docker, also where the other tests have a Postgres without it.
#[tokio::test]
async fn nothing_is_called_saved_that_is_on_one_machine_alone() -> Result<()> {
    let postgres = OwnPostgres::start(free_address()?.port()).await?;
    let db = postgres.database().await?;
    let settings = Settings::new(&db.url())?;
    let mut stage = Stage::with(db, &settings).await?;
    let (opened, new) = (stage.pages.root, stage.pages.child);
    read(at(&stage, opened), &stage.world.a.member).await?;
    // Nobody has it open in the next server.
    stage.server.kill().await?;
    stage.server = settings.start().await?;
    let (owner, top) = (stage.member(&stage.world.a.owner)?, stage.pages.team.top());
    for sql in [
        "ALTER SYSTEM SET synchronous_standby_names = 'away'",
        "SELECT pg_reload_conf()",
    ] {
        stage.db.run(sql, &[]).await?;
    }
    // Postgres reads its settings again in its own time. The first page that is not answered is the one that waits.
    let mut number = 0;
    let (title, refusal) = loop {
        number += 1;
        let title = format!("Page {number}");
        match owner.write_page(top, &title).await {
            Ok(_) => assert!(is_stored(&stage, &title).await?, "{title}"),
            Err(refusal) => break (title, refusal),
        }
    };
    assert_eq!(
        refused(Err::<(), _>(refusal))?,
        ApiErrorCode::OutcomeUnknown
    );
    let waiting = "SELECT pid::text FROM pg_stat_activity WHERE wait_event = 'SyncRep'";
    assert!(!stage.db.texts(waiting, &[]).await?.is_empty());
    assert!(!is_stored(&stage, &title).await?, "it is shown as saved");
    assert!(!owner.titles().await?.contains(&title));
    // The server is not ill, and people open pages, also one that never was. Postgres would end the wait for its copies
    // after 30 seconds, and the browser gives up sooner.
    recovers(&stage).await?;
    assert!(has_document(&stage, opened).await? && !has_document(&stage, new).await?);
    for page in [opened, new] {
        let reading = read(at(&stage, page), &stage.world.a.member);
        let read = tokio::time::timeout(Duration::from_secs(20), reading).await;
        read.with_context(|| format!("{page:?} does not open"))??;
    }
    assert!(has_document(&stage, new).await?);
    let still = stage.db.texts(waiting, &[]).await?;
    assert!(!still.is_empty(), "the change is stored by now");

    for sql in [
        "ALTER SYSTEM RESET synchronous_standby_names",
        "SELECT pg_reload_conf()",
    ] {
        stage.db.run(sql, &[]).await?;
    }
    until("it is stored", async || is_stored(&stage, &title).await).await?;
    owner.write_page(top, "The next one").await?;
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
