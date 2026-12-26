//! The provider ends sessions.

use std::time::{Duration, SystemTime};

use anyhow::Result;
use tokio::task::JoinSet;
use zettel_api::{ConnectionId, InstanceRole};
use zettel_db::sso::{Admit, ConfirmedBy, NewPurpose, ProviderLogout};
use zettel_db::{AccountSignal, Committed};
use zettel_test_support::fixtures::{Actor, ISSUER};

use super::support::{Server, by_secret, pending, rules, secret, session as begun, user};
use crate::identity::sessions::verified;
use crate::identity::still_waits;
use crate::support::session;

const SID: &str = "sid-1";

/// A session at the provider, or none, that began `ago` seconds before now.
async fn at_provider(server: &Server, actor: &Actor, sid: Option<&str>, ago: i32) -> Result<()> {
    actor.began_at(server.test.pool(), ISSUER).await?;
    let id = actor.session.0.to_string();
    let name = "UPDATE sso_sessions SET sid = nullif($2, '') WHERE session_id = $1::uuid";
    server.test.run(name, &[&id, sid.unwrap_or("")]).await?;
    let age = "UPDATE sessions SET created_at = now() - make_interval(secs => $2::text::int)
                WHERE id = $1::uuid";
    server.test.run(age, &[&id, &ago.to_string()]).await?;
    Ok(())
}

#[tokio::test]
async fn a_logout_ends_the_sessions_it_names_and_no_other() -> Result<()> {
    let subject = "subject-of-ana@example.org";
    for (ended, expected) in [
        (
            ProviderLogout::SessionOf { subject, sid: SID },
            &["named", "nameless"][..],
        ),
        (ProviderLogout::Session(SID), &["named"]),
        (
            ProviderLogout::AllOf(subject),
            &["named", "nameless", "other"],
        ),
        (ProviderLogout::Session("sid-9"), &[]),
        (ProviderLogout::AllOf("nobody"), &[]),
    ] {
        let server = Server::new().await?;
        let (db, pool) = (&server.db, server.test.pool());
        server.ana.connect(pool, ISSUER, None).await?;
        let named = server.ana.elsewhere(pool).await?;
        let nameless = server.ana.elsewhere(pool).await?;
        let other = server.ana.elsewhere(pool).await?;
        let ben = Actor::create(pool, "Ben", InstanceRole::User).await?;
        ben.connect(pool, ISSUER, None).await?;
        at_provider(&server, &named, Some(SID), 60).await?;
        at_provider(&server, &nameless, None, 60).await?;
        at_provider(&server, &other, Some("sid-2"), 60).await?;
        at_provider(&server, &ben, Some("sid-3"), 60).await?;

        let mut signals = db.signals();
        let elsewhere = db.end_provider_sessions("other", ended, SystemTime::now());
        assert_eq!(elsewhere.await?, 0);
        let count = db
            .end_provider_sessions(ISSUER, ended, SystemTime::now())
            .await?;
        assert_eq!(usize::try_from(count)?, expected.len(), "{ended:?}");
        for (name, actor) in [
            ("named", &named),
            ("nameless", &nameless),
            ("other", &other),
            ("password", &server.ana),
            ("ben", &ben),
        ] {
            let is_over = session(db, actor).await?.is_none();
            assert_eq!(is_over, expected.contains(&name), "{ended:?} {name}");
        }
        if expected.is_empty() {
            assert!(signals.try_recv().is_err());
        } else {
            let Committed::Account(told) = (*signals.try_recv()?).clone() else {
                anyhow::bail!("not about an account");
            };
            assert_eq!(told.len(), expected.len());
            assert!(told.contains(&AccountSignal::SessionEnded(named.session)));
        }
        server.test.close().await?;
    }
    Ok(())
}

/// authentik keeps the name of a session after its end, so a late token would end the next one.
#[tokio::test]
async fn a_late_logout_spares_a_session_that_began_since() -> Result<()> {
    let server = Server::new().await?;
    let pool = server.test.pool();
    server.ana.connect(pool, ISSUER, None).await?;
    // The logout was written 100 s ago. This one began 30 s after it, and that one 90 s after it.
    let soon = server.ana.elsewhere(pool).await?;
    let later = server.ana.elsewhere(pool).await?;
    at_provider(&server, &soon, Some(SID), 70).await?;
    at_provider(&server, &later, Some(SID), 10).await?;
    let issued_at = SystemTime::now() - Duration::from_secs(100);
    let ended = ProviderLogout::Session(SID);
    let count = server
        .db
        .end_provider_sessions(ISSUER, ended, issued_at)
        .await?;
    assert_eq!(count, 1);
    assert!(session(&server.db, &soon).await?.is_none());
    assert!(session(&server.db, &later).await?.is_some());
    server.test.close().await
}

/// Saying yes later would begin a session for a login that is over.
#[tokio::test]
async fn a_logout_ends_a_question_that_waits() -> Result<()> {
    let server = Server::new().await?;
    let ana = server.principal(&server.ana).await?;
    let connecting = server.connecting(NewPurpose::Link(&ana)).await?;
    user(server.hold(&connecting, &server.claims()?).await?)?;
    let question = server.db.pending_connection(&pending(1), ISSUER).await?;
    assert!(question.is_some());
    let ended = ProviderLogout::Session(SID);
    // One that was written before this login is about an earlier session.
    let earlier = SystemTime::now() - Duration::from_secs(100);
    let count = server.db.end_provider_sessions(ISSUER, ended, earlier);
    assert_eq!(count.await?, 0);
    let question = server.db.pending_connection(&pending(1), ISSUER).await?;
    assert!(question.is_some());
    server
        .db
        .end_provider_sessions(ISSUER, ended, SystemTime::now())
        .await?;
    let question = server.db.pending_connection(&pending(1), ISSUER).await?;
    assert!(question.is_none());
    server.test.close().await
}

/// A sign-in, or a yes, holds what it has written until it commits. The logout has to wait for it, and
/// then end the session it began.
#[tokio::test]
async fn a_logout_waits_for_a_session_that_is_just_beginning() -> Result<()> {
    for by_yes in [false, true] {
        let server = Server::new().await?;
        let (db, pool) = (&server.db, server.test.pool());
        let claims = server.claims()?;
        if by_yes {
            let password = verified(pool, &server.ana).await?;
            let purpose = NewPurpose::PasswordLink(server.ana.id, &password);
            let connecting = server.connecting(purpose).await?;
            user(server.hold(&connecting, &claims).await?)?;
        } else {
            server.ana.connect(pool, ISSUER, None).await?;
        }
        let mut stop = pool.begin().await?;
        sqlx::query("LOCK TABLE sso_sessions IN SHARE MODE")
            .execute(&mut *stop)
            .await?;
        let question = match by_yes {
            true => server.question().await?,
            false => ConnectionId::generate(),
        };
        let mut tasks: JoinSet<Result<()>> = JoinSet::new();
        tasks.spawn({
            let (db, claims) = (db.clone(), claims.clone());
            async move {
                let (token, rules) = (secret(1), rules());
                let session = begun(&token);
                if by_yes {
                    let by = ConfirmedBy::Password {
                        rules: &rules,
                        session,
                    };
                    db.confirm_connection(&pending(1), ISSUER, question, by)
                        .await?;
                } else {
                    let person = claims.person();
                    user(
                        db.sso_sign_in(&person, &rules, Admit::Known, session)
                            .await?,
                    )?;
                }
                Ok(())
            }
        });
        still_waits(&server.test, &mut tasks, 1).await?;
        tasks.spawn({
            let db = db.clone();
            async move {
                let ended = ProviderLogout::SessionOf {
                    subject: "subject-of-ana@example.org",
                    sid: SID,
                };
                let now = SystemTime::now();
                let count = db.end_provider_sessions(ISSUER, ended, now).await?;
                anyhow::ensure!(count == 1, "it ended {count} sessions");
                Ok(())
            }
        });
        still_waits(&server.test, &mut tasks, 2).await?;
        stop.rollback().await?;
        while let Some(done) = tasks.join_next().await {
            done??;
        }
        assert!(by_secret(db, &secret(1)).await?.is_none());
        server.test.close().await?;
    }
    Ok(())
}
