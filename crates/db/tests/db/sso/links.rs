//! Connecting an account, with a question in between.

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{ApiErrorCode, ConnectionId, ConnectionKind, InstanceRole, SsoFailure};
use zettel_db::sso::{Admit, ConfirmedBy, NewPurpose, SsoSession};
use zettel_db::{AccountSignal, Committed};
use zettel_test_support::fixtures::{Actor, ISSUER};

use super::support::{Claims, Server, by_secret, pending, rules, secret, session, user, why};
use crate::identity::sessions::verified;
use crate::support::{refused_as, run, session_hash};

const IDENTITIES: &str = "SELECT subject FROM identities";
const QUESTIONS: &str = "SELECT subject FROM sso_pending_links";

#[tokio::test]
async fn nothing_is_connected_before_the_yes_and_a_yes_counts_once() -> Result<()> {
    let server = Server::new().await?;
    let (db, claims) = (&server.db, server.claims()?);
    let ana = server.principal(&server.ana).await?;
    let connecting = server.connecting(NewPurpose::Link(&ana)).await?;
    user(server.hold(&connecting, &claims).await?)?;
    assert_eq!(server.count(IDENTITIES).await?, 0);

    let held = db.pending_connection(&pending(1), ISSUER).await?;
    let held = held.context("no question")?;
    assert_eq!(held.kind, ConnectionKind::Link);
    assert_eq!(held.account_email.as_str(), "ana@example.org");
    assert_eq!(held.provider_email.as_deref(), Some("ana@example.org"));
    assert_eq!(held.id, server.question().await?);
    assert!(db.pending_connection(&pending(2), ISSUER).await?.is_none());
    assert!(db.pending_connection(&pending(1), "other").await?.is_none());

    let mut both = JoinSet::new();
    for _ in 0..2 {
        let (db, ana) = (db.clone(), ana.clone());
        both.spawn(async move {
            let by = ConfirmedBy::Session(&ana);
            db.confirm_connection(&pending(1), ISSUER, held.id, by)
                .await
        });
    }
    let mut refused = Vec::new();
    while let Some(done) = both.join_next().await {
        refused.push(refused_as(done?));
    }
    refused.sort_by_key(Option::is_some);
    assert_eq!(refused, [None, Some(ApiErrorCode::NotFound)]);
    assert_eq!(server.log().await?, ["sso_connected Ana"]);
    let signed_in = server.sign_in(&claims, Admit::Known, 1).await?;
    assert_eq!(user(signed_in)?, server.ana.id);
    server.test.close().await
}

/// Each yes is wrong in one way. The question is still there afterwards, for the right one.
#[tokio::test]
async fn a_yes_counts_only_from_who_asked_and_for_what_was_shown() -> Result<()> {
    let server = Server::new().await?;
    let (db, pool) = (&server.db, server.test.pool());
    let ana = server.principal(&server.ana).await?;
    let elsewhere = server.ana.elsewhere(pool).await?;
    let elsewhere = server.principal(&elsewhere).await?;
    let root = server.principal(&server.root).await?;
    let connecting = server.connecting(NewPurpose::Link(&ana)).await?;
    user(server.hold(&connecting, &server.claims()?).await?)?;
    let (token, rules) = (secret(1), rules());
    let by_password = ConfirmedBy::Password {
        rules: &rules,
        session: session(&token),
    };
    let unauthenticated = ApiErrorCode::Unauthenticated;
    let (question, other) = (server.question().await?, ConnectionId::generate());
    for (n, id, by, expected) in [
        (
            2,
            question,
            ConfirmedBy::Session(&ana),
            ApiErrorCode::NotFound,
        ),
        (1, other, ConfirmedBy::Session(&ana), ApiErrorCode::NotFound),
        (
            1,
            question,
            ConfirmedBy::Session(&elsewhere),
            unauthenticated,
        ),
        (1, question, ConfirmedBy::Session(&root), unauthenticated),
        (1, question, by_password, unauthenticated),
    ] {
        let refused = db.confirm_connection(&pending(n), ISSUER, id, by).await;
        assert_eq!(refused_as(refused), Some(expected), "{n} {id:?} {by:?}");
        assert_eq!(server.count(IDENTITIES).await?, 0);
        assert_eq!(server.count(QUESTIONS).await?, 1);
    }
    assert!(by_secret(db, &token).await?.is_none());
    let by = ConfirmedBy::Session(&ana);
    db.confirm_connection(&pending(1), ISSUER, question, by)
        .await?;
    server.test.close().await
}

#[tokio::test]
async fn a_question_ends_with_time_with_the_session_and_with_a_no() -> Result<()> {
    for (end, expected) in [
        (
            "UPDATE sso_pending_links SET expires_at = now() WHERE user_id = $1",
            ApiErrorCode::NotFound,
        ),
        (
            "DELETE FROM sessions WHERE user_id = $1",
            ApiErrorCode::NotFound,
        ),
        (
            "UPDATE sessions SET expires_at = now() WHERE user_id = $1",
            ApiErrorCode::Unauthenticated,
        ),
        (
            "UPDATE users SET disabled_at = now() WHERE id = $1",
            ApiErrorCode::Unauthenticated,
        ),
    ] {
        let server = Server::new().await?;
        let ana = server.principal(&server.ana).await?;
        let connecting = server.connecting(NewPurpose::Link(&ana)).await?;
        user(server.hold(&connecting, &server.claims()?).await?)?;
        let question = server.question().await?;
        run(server.test.pool(), end, &server.ana).await?;
        let by = ConfirmedBy::Session(&ana);
        let refused = server
            .db
            .confirm_connection(&pending(1), ISSUER, question, by)
            .await;
        assert_eq!(refused_as(refused), Some(expected), "{end}");
        assert_eq!(server.count(IDENTITIES).await?, 0, "{end}");
        // An attempt that comes back now is refused as well.
        let late = server.hold(&connecting, &server.claims()?).await;
        if expected == ApiErrorCode::Unauthenticated {
            assert_eq!(why(late?), Some(SsoFailure::Expired), "{end}");
        }
        server.test.close().await?;
    }

    let server = Server::new().await?;
    let ana = server.principal(&server.ana).await?;
    let connecting = server.connecting(NewPurpose::Link(&ana)).await?;
    user(server.hold(&connecting, &server.claims()?).await?)?;
    server.db.drop_connection(&pending(1)).await?;
    server.db.drop_connection(&pending(1)).await?;
    assert_eq!(server.count(QUESTIONS).await?, 0);
    server.test.close().await
}

/// Before the question, and again after it.
#[tokio::test]
async fn neither_side_can_be_connected_twice() -> Result<()> {
    let server = Server::new().await?;
    let (db, pool) = (&server.db, server.test.pool());
    let ana = server.principal(&server.ana).await?;
    let (claims, ben) = (server.claims()?, Claims::of("Ben")?);

    // The person at the provider belongs to Ben's account, or Ana's account to Ben.
    let actor = Actor::create(pool, "Ben", InstanceRole::User).await?;
    actor.connect(pool, ISSUER, None).await?;
    let connecting = server.connecting(NewPurpose::Link(&ana)).await?;
    let refused = server.hold(&connecting, &ben).await?;
    assert_eq!(why(refused), Some(SsoFailure::AlreadyLinked));

    user(server.hold(&connecting, &claims).await?)?;
    let question = server.question().await?;
    let other = "INSERT INTO identities (issuer, subject, user_id)
                 VALUES ('https://auth.example.org/application/o/zettel/', 'other', $1)";
    run(pool, other, &server.ana).await?;
    let by = ConfirmedBy::Session(&ana);
    let refused = db
        .confirm_connection(&pending(1), ISSUER, question, by)
        .await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Conflict));
    db.drop_connection(&pending(1)).await?;
    let refused = server.hold(&connecting, &claims).await?;
    assert_eq!(why(refused), Some(SsoFailure::AlreadyLinked));
    assert_eq!(server.count(IDENTITIES).await?, 2);
    assert_eq!(server.log().await?, [""; 0]);
    server.test.close().await
}

#[tokio::test]
async fn a_yes_after_a_password_signs_in_as_if_at_the_provider() -> Result<()> {
    let server = Server::new().await?;
    let (db, pool) = (&server.db, server.test.pool());
    let password = verified(pool, &server.ana).await?;
    let purpose = NewPurpose::PasswordLink(server.ana.id, &password);
    let connecting = server.connecting(purpose).await?;
    user(server.hold(&connecting, &server.claims()?).await?)?;
    let question = server.question().await?;
    let held = db.pending_connection(&pending(1), ISSUER).await?;
    assert_eq!(held.map(|held| held.kind), Some(ConnectionKind::SignIn));

    let ana = server.principal(&server.ana).await?;
    let by = ConfirmedBy::Session(&ana);
    let refused = db
        .confirm_connection(&pending(1), ISSUER, question, by)
        .await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Unauthenticated));

    let (token, rules, replaced) = (secret(1), rules(), session_hash(&server.root)?);
    let mut signals = db.signals();
    let by = ConfirmedBy::Password {
        rules: &rules,
        session: SsoSession {
            replaces: Some(&replaced),
            ..session(&token)
        },
    };
    db.confirm_connection(&pending(1), ISSUER, question, by)
        .await?;
    let ended = AccountSignal::SessionEnded(server.root.session);
    assert_eq!(*signals.try_recv()?, Committed::Account(vec![ended]));
    let found = by_secret(db, &token).await?.context("signed in")?;
    assert_eq!(found.user_id(), server.ana.id);
    let began = "SELECT sid || (auth_time > now() - interval '1 minute')::text FROM sso_sessions";
    let began = server.test.texts(began, &[]).await?;
    assert_eq!(began, [Some("sid-1true".to_owned())]);
    server.test.close().await
}
