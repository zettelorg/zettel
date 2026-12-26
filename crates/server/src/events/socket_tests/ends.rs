//! Why a socket ends, and that nothing is said before the goodbye that should not be.

use std::time::Instant;

use tokio_tungstenite::tungstenite::Message;
use zettel_api::TokenScope;

use super::*;

fn ended(actor: &Actor) -> Committed {
    Committed::Account(vec![AccountSignal::SessionEnded(actor.session)])
}

/// Its checks before the upgrade are over, and nobody announces to it yet.
#[tokio::test]
async fn what_ends_between_the_upgrade_and_the_subscription_counts() -> Result<()> {
    let rig = Rig::new().await?;
    let (member, guest) = (&rig.world.a.member, &rig.world.a.guest);
    let secret = rig
        .world
        .a
        .api_token(&rig.test_db, member, TokenScope::Read)
        .await?;
    let bearer = format!("Bearer {secret}");

    let held = Arc::clone(&rig.hooks.may_start).acquire_many_owned(1000);
    let held = held.await?;
    let mut signed_out = rig.connect(member).await?;
    let mut removed = rig.connect(guest).await?;
    let mut program = rig.open((header::AUTHORIZATION, &bearer), ROOMY).await?;
    rig.hooks.upgraded.acquire_many(3).await?.forget();
    rig.sign_out(member).await?;
    rig.remove(guest).await?;
    let revoke = "DELETE FROM api_tokens";
    rig.test_db.run(revoke, &[]).await?;
    rig.announce_all(ended(member));
    drop(held);

    signed_out.ends_with(4401).await?;
    removed.ends_with(4403).await?;
    program.ends_with(4401).await?;
    rig.close().await
}

/// It has been checked who they are, and what they may read is still being loaded.
#[tokio::test]
async fn what_ends_while_the_database_answers_counts() -> Result<()> {
    let rig = Rig::new().await?;
    // Keeps everybody from reading the lists.
    let hold = "DO $$ BEGIN
                  LOCK TABLE access_lists;
                  FOR waited IN 1..1000 LOOP
                    EXIT WHEN EXISTS (SELECT 1 FROM groups WHERE name = 'done');
                    PERFORM pg_sleep(0.01);
                  END LOOP;
                END $$";
    let meanwhile = async {
        rig.until_list_locks("true", 1).await?;
        let (member, guest) = (&rig.world.a.member, &rig.world.a.guest);
        let mut signed_out = rig.connect(member).await?;
        let mut removed = rig.connect(guest).await?;
        rig.until_list_locks("false", 2).await?;
        rig.sign_out(member).await?;
        rig.announce_all(ended(member));
        signed_out.ends_with(4401).await?;
        rig.remove(guest).await?;
        rig.announce(vec![WorkspaceSignal::AccessChanged]);
        let release = "UPDATE groups SET name = 'done' WHERE id = $1::uuid";
        rig.change(release, &[rig.world.a.group.0]).await?;
        removed.ends_with(4403).await
    };
    tokio::try_join!(rig.test_db.run(hold, &[]), meanwhile)?;
    rig.close().await
}

/// The same for whoever missed the announcement because too many came at once.
#[tokio::test]
async fn what_ends_while_a_socket_lags_counts() -> Result<()> {
    let rig = Rig::new().await?;
    let (member, guest, owner) = (&rig.world.a.member, &rig.world.a.guest, &rig.world.a.owner);
    let mut signed_out = rig.ready(member).await?;
    let mut removed = rig.ready(guest).await?;
    let mut stays = rig.ready(owner).await?;
    rig.sign_out(member).await?;
    rig.remove(guest).await?;
    // Without waiting in between, so no socket gets its turn before the end.
    rig.announce_all(ended(member));
    rig.announce(vec![WorkspaceSignal::AccessChanged]);
    for _ in 0..1100 {
        rig.announce(vec![WorkspaceSignal::WorkspaceChanged]);
    }
    signed_out.ends_with(4401).await?;
    removed.ends_with(4403).await?;

    // And one that may stay hears of it once.
    stays.hears(WorkspaceEvent::Resync).await?;
    rig.announce(vec![WorkspaceSignal::MembersChanged]);
    stays.hears(WorkspaceEvent::MembersChanged).await?;
    rig.close().await
}

#[tokio::test]
async fn whatever_ends_access_ends_the_socket_at_once() -> Result<()> {
    let rig = Rig::new().await?;
    let (member, guest, owner) = (&rig.world.a.member, &rig.world.a.guest, &rig.world.a.owner);
    let mut signed_out = rig.ready(member).await?;
    let elsewhere = member.elsewhere(rig.test_db.pool()).await?;
    let mut other_browser = rig.ready(&elsewhere).await?;
    let mut removed = rig.ready(guest).await?;
    let mut stays = rig.ready(owner).await?;

    let before = Instant::now();
    rig.announce(vec![WorkspaceSignal::WorkspaceChanged]);
    rig.announce_all(ended(member));
    // Both were there at its next turn, and then the goodbye is all it says.
    signed_out.ends_with(4401).await?;
    assert!(before.elapsed() < Duration::from_secs(1));
    other_browser
        .hears(WorkspaceEvent::WorkspaceChanged)
        .await?;
    removed.hears(WorkspaceEvent::WorkspaceChanged).await?;
    stays.hears(WorkspaceEvent::WorkspaceChanged).await?;

    rig.remove(guest).await?;
    rig.announce(vec![
        WorkspaceSignal::MembersChanged,
        WorkspaceSignal::AccessChanged,
    ]);
    removed.ends_with(4403).await?;
    // Nothing about their own access changed.
    stays.hears(WorkspaceEvent::MembersChanged).await?;
    rig.announce(vec![WorkspaceSignal::WorkspaceDeleted]);
    stays.ends_with(4404).await?;
    rig.close().await
}

/// The database is slow, or many ask it at once.
#[tokio::test]
async fn whoever_is_signed_out_does_not_wait_for_the_database() -> Result<()> {
    let rig = Rig::new().await?;
    let member = &rig.world.a.member;
    let mut client = rig.ready(member).await?;
    let busy = rig.hooks.loads.acquire_many(4).await?;
    rig.announce(vec![WorkspaceSignal::AccessChanged]);
    tokio::time::sleep(Duration::from_millis(100)).await;
    rig.announce_all(ended(member));
    client.ends_with(4401).await?;
    drop(busy);
    rig.close().await
}

/// Nobody announces that a session has expired.
#[tokio::test]
async fn an_expired_session_is_noticed() -> Result<()> {
    let rig = Rig::with_pace(Pace {
        check: Duration::from_millis(200),
        ..Pace::DEFAULT
    })
    .await?;
    let mut client = rig.ready(&rig.world.a.member).await?;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let expire = "UPDATE sessions SET expires_at = now() WHERE id = $1::uuid";
    rig.change(expire, &[rig.world.a.member.session.0]).await?;
    client.ends_with(4401).await?;
    rig.close().await
}

#[tokio::test]
async fn a_socket_that_cannot_learn_what_changed_ends() -> Result<()> {
    let rig = Rig::new().await?;
    let mut client = rig.ready(&rig.world.a.member).await?;
    let hide = "ALTER TABLE access_grants RENAME TO gone";
    rig.test_db.run(hide, &[]).await?;
    rig.announce(vec![WorkspaceSignal::AccessChanged]);
    client.ends_with(1011).await?;
    rig.close().await
}

#[tokio::test]
async fn a_client_has_nothing_to_say() -> Result<()> {
    let rig = Rig::new().await?;
    for said in [
        Message::text("hello"),
        Message::binary(vec![1]),
        Message::text("x".repeat(100_000)),
    ] {
        let mut client = rig.ready(&rig.world.a.member).await?;
        client.stream.send(said).await?;
        client.ends_with(1008).await?;
    }
    rig.close().await
}

/// A laptop that was closed: the connection is there, and nobody answers.
#[tokio::test]
async fn a_client_that_answers_no_ping_is_gone() -> Result<()> {
    let rig = Rig::with_pace(Pace {
        ping: Duration::from_millis(50),
        silence: Duration::from_millis(400),
        ..Pace::DEFAULT
    })
    .await?;
    let mut asleep = rig.ready(&rig.world.a.member).await?;
    let mut awake = rig.ready(&rig.world.a.owner).await?;
    // Reading is what answers the pings, and only one of them does it.
    let (quiet, lost) = tokio::join!(
        tokio::time::timeout(Duration::from_secs(2), awake.next()),
        async {
            tokio::time::sleep(Duration::from_secs(1)).await;
            asleep.next().await
        }
    );
    assert!(quiet.is_err(), "{quiet:?}");
    assert_eq!(lost?, Heard::Lost);
    rig.announce(vec![WorkspaceSignal::WorkspaceChanged]);
    awake.hears(WorkspaceEvent::WorkspaceChanged).await?;
    rig.close().await
}

#[tokio::test]
async fn a_server_that_stops_says_so() -> Result<()> {
    let rig = Rig::new().await?;
    let mut client = rig.ready(&rig.world.a.member).await?;
    rig.state.shutdown().cancel();
    client.ends_with(1001).await?;
    // Also to one that comes too late.
    let mut late = rig.connect(&rig.world.a.member).await?;
    late.ends_with(1001).await?;
    rig.close().await
}
