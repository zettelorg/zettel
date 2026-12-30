//! What a socket hears while it waits for the database, and what it says when a session is not there.

use std::time::Instant;

use zettel_api::{SessionId, TokenScope};

use super::*;

/// Gives the member's session another id, as a change of the password does.
async fn renew(rig: &Rig) -> Result<Committed> {
    let (old, new) = (rig.world.a.member.session, SessionId::generate());
    let sql = "UPDATE sessions SET id = $2::uuid WHERE id = $1::uuid";
    rig.change(sql, &[old.0, new.0]).await?;
    let renewed = AccountSignal::SessionRenewed { old, new };
    Ok(Committed::Account(vec![renewed]))
}

#[tokio::test]
async fn a_socket_listens_while_it_checks_the_session() -> Result<()> {
    let rig = Rig::with_pace(Pace {
        check: Duration::from_millis(100),
        ..Pace::default()
    })
    .await?;
    let (member, owner) = (&rig.world.a.member, &rig.world.a.owner);
    let mut disabled = rig.ready(member).await?;
    let mut other = rig.ready(owner).await?;
    let meanwhile = async {
        rig.until_locks("sessions", "false", 2).await?;
        let disabled_now = AccountSignal::UserDisabled(member.id);
        rig.announce_all(Committed::Account(vec![disabled_now]));
        disabled.ends_with(4401).await?;
        rig.announce(vec![WorkspaceSignal::WorkspaceDeleted]);
        other.ends_with(4404).await?;
        rig.release().await
    };
    rig.while_locked("sessions", meanwhile).await?;
    rig.close().await
}

/// What a check hears must not be lost with it.
#[tokio::test]
async fn what_happens_during_a_check_is_told_after_it() -> Result<()> {
    let rig = Rig::with_pace(Pace {
        check: Duration::from_millis(500),
        ..Pace::default()
    })
    .await?;
    let mut client = rig.ready(&rig.world.a.member).await?;
    let meanwhile = async {
        rig.until_locks("sessions", "false", 1).await?;
        rig.announce(vec![WorkspaceSignal::WorkspaceChanged]);
        // The socket hears it while it still waits.
        rig.heard().await?;
        rig.release().await
    };
    rig.while_locked("sessions", meanwhile).await?;
    client.hears(WorkspaceEvent::WorkspaceChanged).await?;
    rig.close().await
}

/// The browser may not have its new cookie yet. If it heard that it is signed out, it would ask who is
/// signed in, and hear that nobody is.
#[tokio::test]
async fn a_new_password_is_no_sign_out_however_it_is_noticed() -> Result<()> {
    let rig = Rig::new().await?;
    let mut client = rig.ready(&rig.world.a.member).await?;
    let held = Arc::clone(&rig.hooks.may_start).acquire_many_owned(1000);
    let held = held.await?;
    let mut new = rig.connect(&rig.world.a.member).await?;
    rig.hooks.upgraded.acquire_many(2).await?.forget();
    let renewed = renew(&rig).await?;
    // For the open one, the announcement comes only after it has looked for its session: the look is held at
    // the door, and let through. It gives its turn back when it has the answer, and not when the database
    // has it.
    let looked = async {
        rig.announce(vec![ACCESS_CHANGED]);
        rig.until_locks("sessions", "false", 1).await?;
        rig.release().await?;
        zettel_test_support::until("it has its answer", async || Ok(rig.asking() == 0)).await
    };
    rig.while_locked("sessions", looked).await?;
    rig.announce_all(renewed);
    client.ends_with(1012).await?;
    // The other was held back between the upgrade and its first step. What was announced meanwhile waits for it.
    drop(held);
    new.ends_with(1012).await?;
    rig.close().await
}

/// 38 sockets of somebody who leaves. Each finds that its session or token is gone, without being told.
#[tokio::test]
async fn those_who_are_gone_do_not_keep_the_others_waiting() -> Result<()> {
    let rig = Rig::new().await?;
    let member = &rig.world.a.member;
    let secret = rig
        .world
        .a
        .api_token(&rig.test_db, member, TokenScope::Read)
        .await?;
    let bearer = format!("Bearer {secret}");
    let mut leaving = Vec::new();
    for _ in 0..19 {
        leaving.push(rig.ready(member).await?);
        let mut program = rig.open((header::AUTHORIZATION, &bearer), ROOMY).await?;
        program.hears(WorkspaceEvent::Ready).await?;
        leaving.push(program);
    }
    let mut owner = rig.ready(&rig.world.a.owner).await?;
    rig.sign_out(member).await?;
    rig.remove(member).await?;
    let before = Instant::now();
    rig.announce(vec![WorkspaceSignal::MembersChanged, ACCESS_CHANGED]);
    owner.hears(WorkspaceEvent::MembersChanged).await?;
    let took = before.elapsed();
    assert!(took < Duration::from_millis(1500), "{took:?}");
    for client in &mut leaving {
        client.ends_with(4401).await?;
    }
    rig.close().await
}
