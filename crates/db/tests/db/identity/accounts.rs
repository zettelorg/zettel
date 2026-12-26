//! One's own account, and where it is signed in.

use anyhow::{Context as _, Result};
use zettel_api::{ApiErrorCode, DisplayName, EmailAddress, SessionDevice, SessionId};
use zettel_db::{AccountSignal, Committed};

use crate::support::{refused_as, run, session, world};

#[tokio::test]
async fn only_an_account_that_can_sign_in_has_a_password_to_check() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pool = test_db.pool();
    let email = |text: &str| EmailAddress::try_from(text.to_owned());
    let typed = email(&world.both.email.to_uppercase())?;
    let (found, _) = db.password_hash(&typed).await?.context("found")?;
    assert_eq!(found, world.both.id);
    for (actor, change) in [
        (
            &world.a.member,
            "UPDATE users SET disabled_at = now() WHERE id = $1",
        ),
        (
            &world.a.guest,
            "UPDATE users SET password_hash = NULL WHERE id = $1",
        ),
    ] {
        run(pool, change, actor).await?;
        assert!(db.password_hash(&email(&actor.email)?).await?.is_none());
    }
    let nobody = db.password_hash(&email("nobody@example.org")?).await?;
    assert!(nobody.is_none());
    test_db.close().await
}

#[tokio::test]
async fn a_new_name_is_the_accounts_own() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let ana = session(&db, &world.both).await?.context("signed in")?;
    let name = DisplayName::try_from("Ana Smith".to_owned())?;
    let me = db.update_profile(&ana, &name).await?;
    assert_eq!((me.user_id, &me.display_name), (world.both.id, &name));
    assert_eq!(db.me(&ana).await?, me);
    let named = "SELECT id::text FROM users WHERE display_name = 'Ana Smith'";
    let named = test_db.texts(named, &[]).await?;
    assert_eq!(named, [Some(world.both.id.0.to_string())]);
    test_db.close().await
}

#[tokio::test]
async fn sessions_are_listed_by_their_last_use_without_those_that_are_over() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let mut made = Vec::new();
    for change in [
        "UPDATE sessions SET last_seen_at = now() - interval '2 days' WHERE id = $1::uuid",
        "UPDATE sessions SET last_seen_at = now() - interval '1 day', ip = '192.0.2.1',
                user_agent = 'Firefox' WHERE id = $1::uuid",
        "UPDATE sessions SET expires_at = now() WHERE id = $1::uuid",
        "UPDATE sessions SET last_seen_at = now() - interval '31 days' WHERE id = $1::uuid",
    ] {
        let id = SessionId::generate();
        let insert = "INSERT INTO sessions (id, user_id, token_sha256, expires_at)
                      VALUES ($1::uuid, $2::uuid, sha256($1::bytea), now() + interval '1 day')";
        let (id_text, user) = (id.0.to_string(), world.both.id.0.to_string());
        test_db.run(insert, &[&id_text, &user]).await?;
        assert_eq!(test_db.run(change, &[&id_text]).await?, 1);
        made.push(id);
    }
    let ana = session(&db, &world.both).await?.context("signed in")?;
    let listed = db.sessions(&ana).await?;
    let ids: Vec<_> = listed.iter().map(|one| (one.id, one.device)).collect();
    let expected = [
        (world.both.session, SessionDevice::This),
        (made[1], SessionDevice::Other),
        (made[0], SessionDevice::Other),
    ];
    assert_eq!(ids, expected);
    assert_eq!(listed[1].ip.as_deref(), Some("192.0.2.1"));
    assert_eq!(listed[1].user_agent.as_deref(), Some("Firefox"));
    assert!(listed[1].created_at > listed[1].last_seen_at);

    test_db.close().await
}

#[tokio::test]
async fn a_session_is_ended_by_its_own_account_only() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let ana = session(&db, &world.both).await?.context("signed in")?;
    let mut signals = db.signals();
    for id in [world.outsider.session, SessionId::generate()] {
        let refused = db.end_own_session(&ana, id).await;
        assert_eq!(refused_as(refused), Some(ApiErrorCode::NotFound));
    }
    assert!(signals.try_recv().is_err());
    assert!(session(&db, &world.outsider).await?.is_some());

    db.end_own_session(&ana, world.both.session).await?;
    let ended = AccountSignal::SessionEnded(world.both.session);
    assert_eq!(*signals.try_recv()?, Committed::Account(vec![ended]));
    assert!(session(&db, &world.both).await?.is_none());
    test_db.close().await
}

#[tokio::test]
async fn ending_the_other_sessions_keeps_this_one() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let user = world.both.id.0.to_string();
    let second = "INSERT INTO sessions (id, user_id, token_sha256, expires_at)
                  VALUES ($1::uuid, $1::uuid, sha256($1::bytea), now() + interval '1 day')";
    test_db.run(second, &[&user]).await?;
    let ana = session(&db, &world.both).await?.context("signed in")?;
    let mut signals = db.signals();
    db.end_other_sessions(&ana).await?;
    let ended = AccountSignal::UserSessionsEnded {
        user_id: world.both.id,
        except: Some(world.both.session),
    };
    assert_eq!(*signals.try_recv()?, Committed::Account(vec![ended]));
    let left = "SELECT id::text FROM sessions WHERE user_id = $1::uuid";
    let left = test_db.texts(left, &[&user]).await?;
    assert_eq!(left, [Some(world.both.session.0.to_string())]);
    assert!(session(&db, &world.outsider).await?.is_some());
    test_db.close().await
}
