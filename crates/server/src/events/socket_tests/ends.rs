//! Why a socket ends, and that nothing is said before the goodbye that should not be.

use std::time::Instant;

use tokio::io::AsyncWriteExt as _;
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
    let meanwhile = async {
        let (member, guest) = (&rig.world.a.member, &rig.world.a.guest);
        let mut signed_out = rig.connect(member).await?;
        let mut removed = rig.connect(guest).await?;
        rig.until_locks("access_lists", "false", 2).await?;
        rig.sign_out(member).await?;
        rig.announce_all(ended(member));
        signed_out.ends_with(4401).await?;
        rig.remove(guest).await?;
        rig.announce(vec![ACCESS_CHANGED]);
        rig.release().await?;
        removed.ends_with(4403).await
    };
    rig.while_locked("access_lists", meanwhile).await?;
    rig.close().await
}

/// The same for whoever missed the announcement because too many came at once. Nobody can tell then
/// whether a session ended or got another id, so a browser is asked to connect again, and is refused if it
/// is signed out.
#[tokio::test]
async fn what_ends_while_a_socket_lags_counts() -> Result<()> {
    let rig = Rig::new().await?;
    let (member, guest, owner) = (&rig.world.a.member, &rig.world.a.guest, &rig.world.a.owner);
    let mut signed_out = rig.ready(member).await?;
    let mut removed = rig.ready(guest).await?;
    let mut stays = rig.ready(owner).await?;
    let secret = rig
        .world
        .a
        .api_token(&rig.test_db, member, TokenScope::Read)
        .await?;
    let bearer = format!("Bearer {secret}");
    let mut program = rig.open((header::AUTHORIZATION, &bearer), ROOMY).await?;
    program.hears(WorkspaceEvent::Ready).await?;
    rig.sign_out(member).await?;
    rig.test_db.run("DELETE FROM api_tokens", &[]).await?;
    rig.remove(guest).await?;
    // Without waiting in between, so no socket gets its turn before the end.
    rig.announce_all(ended(member));
    rig.announce(vec![ACCESS_CHANGED]);
    for _ in 0..1100 {
        rig.announce(vec![WorkspaceSignal::WorkspaceChanged]);
    }
    signed_out.ends_with(1012).await?;
    program.ends_with(4401).await?;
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
    rig.announce(vec![WorkspaceSignal::MembersChanged, ACCESS_CHANGED]);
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
    let busy = rig.busy().await?;
    rig.announce(vec![ACCESS_CHANGED]);
    // It waits for its turn to ask.
    rig.heard().await?;
    rig.announce_all(ended(member));
    client.ends_with(4401).await?;
    drop(busy);
    rig.close().await
}

/// Nobody announces that a session has expired. So a socket looks at its session from time to time, and stays
/// when it is good.
#[tokio::test]
async fn an_expired_session_is_noticed() -> Result<()> {
    let rig = Rig::with_pace(Pace {
        check: Duration::from_millis(200),
        ..Pace::default()
    })
    .await?;
    let mut client = rig.ready(&rig.world.a.member).await?;
    let looks = async {
        rig.until_locks("sessions", "false", 1).await?;
        rig.release().await
    };
    rig.while_locked("sessions", looks).await?;
    rig.announce(vec![WorkspaceSignal::WorkspaceChanged]);
    client.hears(WorkspaceEvent::WorkspaceChanged).await?;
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
    rig.announce(vec![ACCESS_CHANGED]);
    client.ends_with(1011).await?;
    rig.close().await
}

/// The last of them is longer than the server reads: most of it is still on its way when the server says no.
/// A connection that is closed with something unread is reset, and a reset can overtake the reason.
#[tokio::test]
async fn a_client_has_nothing_to_say() -> Result<()> {
    let rig = Rig::new().await?;
    for said in [
        Message::text("hello"),
        Message::binary(vec![1]),
        Message::text("x".repeat(100_000)),
    ] {
        let bytes = said.len();
        let mut client = rig.ready(&rig.world.a.member).await?;
        client.stream.send(said).await?;
        client.ends_with(1008).await?;
        let over = client.is_over().await;
        over.with_context(|| format!("after {bytes} bytes"))?;
    }
    rig.close().await
}

/// The server need not wait for a message that is too long already, whole or in parts.
#[tokio::test]
async fn a_long_message_is_refused_before_it_is_there() -> Result<()> {
    let rig = Rig::new().await?;
    // The head of a frame as in RFC 6455: text, whether it is the last part, its length in two bytes, and
    // a mask of zeros.
    let part = |first: u8, length: u16| {
        let mut head = vec![first, 0x80 | 126];
        head.extend(length.to_be_bytes());
        head.extend([0; 4]);
        head
    };
    let whole = part(0x81, 5000);
    let mut parts = part(0x01, 3000);
    parts.extend([b'x'; 3000]);
    parts.extend(part(0x00, 3000));
    parts.extend([b'x'; 3000]);
    for sent in [whole, parts] {
        let mut client = rig.ready(&rig.world.a.member).await?;
        client.stream.get_mut().write_all(&sent).await?;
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
        ..Pace::default()
    })
    .await?;
    let mut asleep = rig.ready(&rig.world.a.member).await?;
    let mut awake = rig.ready(&rig.world.a.owner).await?;
    // Reading is what answers the pings, and only one of them does it, until the server has one socket left. Only
    // then is the other one read, and all that it is told is that the connection is gone. That takes the second
    // which the server gives it, and the one that answers goes on answering meanwhile.
    let lost = async {
        zettel_test_support::until("the one that says nothing is given up", async || {
            Ok(rig.sockets() == 1)
        })
        .await?;
        asleep.next().await
    };
    tokio::select! {
        heard = awake.next() => anyhow::bail!("the one that answers was told {heard:?}"),
        lost = lost => assert_eq!(lost?, Heard::Lost),
    }
    rig.announce(vec![WorkspaceSignal::WorkspaceChanged]);
    awake.hears(WorkspaceEvent::WorkspaceChanged).await?;
    rig.close().await
}

/// Somebody was signed out while their laptop was closed, and then the server is told to stop.
#[tokio::test]
async fn a_goodbye_that_nobody_hears_does_not_keep_the_server() -> Result<()> {
    let rig = Rig::new().await?;
    let member = &rig.world.a.member;
    let _asleep = rig.ready(member).await?;
    let mut witness = rig.ready(member).await?;
    rig.announce_all(ended(member));
    witness.ends_with(4401).await?;
    let before = Instant::now();
    rig.state.shutdown().cancel();
    rig.state.sockets().close();
    rig.state.sockets().wait().await;
    let took = before.elapsed();
    assert!(took < Duration::from_secs(3), "{took:?}");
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
