//! Signing in to the desktop app through the browser of the system: what is stored on the way, and who comes first.
//! What it looks like from outside is in `crates/server/tests/http/sso/app/`.

use std::time::{Duration, SystemTime};

use anyhow::{Context as _, Result, bail};
use tokio::task::JoinSet;
use zettel_api::{
    AppPort, AppSignIn, AppSignInCode, AppSignInPurpose, AppSignInVerifier, SsoFailure,
};
use zettel_db::sso::{
    Admit, AppAttempt, AppClaim, AppClaimed, AppGets, NewPurpose, ProviderLogout, SsoOutcome,
    SsoPurpose,
};
use zettel_db::{Db, SecretHash};
use zettel_test_support::fixtures::ISSUER;

use super::support::{Claims, Server, by_secret, pending, rules, secret, session, state};
use crate::identity::still_waits;

const WAITING: &str = "SELECT id::text FROM sso_app_sign_ins";

fn verifier(n: u8) -> SecretHash<AppSignInVerifier> {
    SecretHash::of(&AppSignInVerifier::from_bytes(&[n; 32]))
}

fn code(n: u8) -> SecretHash<AppSignInCode> {
    SecretHash::of(&AppSignInCode::from_bytes(&[n; 32]))
}

/// What the app gives the browser, whose verifier is `verifier(1)`.
fn asked(purpose: AppSignInPurpose) -> Result<AppSignIn> {
    let challenge: [u8; 32] = verifier(1).as_bytes().try_into()?;
    Ok(AppSignIn {
        purpose,
        challenge: challenge.into(),
        state: [2; 32].into(),
        port: AppPort::try_from(4000)?,
    })
}

fn attempt(began: SystemTime) -> Result<AppAttempt> {
    Ok(AppAttempt {
        app: asked(AppSignInPurpose::SignIn)?,
        began,
        logged_in_at: None,
    })
}

/// Somebody comes back from the provider for the app, who began at `began`.
async fn hold(
    server: &Server,
    claims: &Claims,
    admit: Admit,
    began: SystemTime,
) -> Result<Result<(), SsoFailure>> {
    let (secret, attempt) = (pending(1), attempt(began)?);
    let person = claims.person();
    Ok((server.db)
        .hold_app_sign_in(&secret, &attempt, &person, admit)
        .await?)
}

/// Everything up to the code.
pub(super) async fn says_yes(server: &Server, claims: &Claims, admit: Admit) -> Result<()> {
    let db = &server.db;
    if let Err(why) = hold(server, claims, admit, SystemTime::now()).await? {
        bail!("refused: {why:?}");
    }
    let question = db.app_question(&pending(1), ISSUER).await?;
    let id = question.context("no question")?.id;
    let waits = db
        .answer_app_sign_in(&pending(1), ISSUER, id, Some(&code(1)))
        .await?;
    assert_eq!(waits.port.get(), 4000);
    Ok(())
}

/// The app comes for its session with the code of a yes.
pub(super) async fn comes(db: &Db, admit: Admit, n: u8) -> Result<SsoOutcome> {
    let (token, rules) = (secret(n), rules());
    let claim = AppClaim {
        issuer: ISSUER,
        purpose: AppSignInPurpose::SignIn,
        code: &code(1),
        verifier: &verifier(1),
    };
    let gets = AppGets::Session {
        rules: &rules,
        admit,
        session: session(&token),
    };
    match db.claim_app_session(&claim, gets).await? {
        AppClaimed::By(_, outcome) => Ok(outcome),
        AppClaimed::Nothing => bail!("the code is worth nothing"),
    }
}

#[tokio::test]
async fn an_attempt_for_the_app_comes_back_as_it_was() -> Result<()> {
    let server = Server::new().await?;
    for purpose in AppSignInPurpose::ALL {
        let app = asked(*purpose)?;
        let begun = NewPurpose::App(&app);
        server.db.begin_sso(&state(1), ISSUER, begun).await?;
        let attempt = server.db.take_sso_attempt(&state(1), ISSUER).await?;
        let SsoPurpose::App(back) = attempt.context("none")?.purpose else {
            bail!("another purpose than {app:?}");
        };
        assert_eq!(back, app);
    }
    server.test.close().await
}

/// A copy of the database lets nobody in: what opens something is stored as its hash.
#[tokio::test]
async fn no_secret_is_stored_as_it_is() -> Result<()> {
    let server = Server::new().await?;
    let cy = Claims::of("Cy")?;
    says_yes(&server, &cy, Admit::Anyone).await?;
    let stored = "SELECT to_jsonb(a)::text FROM sso_app_sign_ins a";
    let stored = server.test.texts(stored, &[]).await?;
    let stored = stored.into_iter().flatten().collect::<String>();
    assert!(
        stored.contains(&hex::encode(code(1).as_bytes())),
        "{stored}"
    );
    for secret in [hex::encode([1; 32]), hex::encode(hex::encode([1; 32]))] {
        assert!(!stored.contains(&secret), "{stored}");
    }
    server.test.close().await
}

/// The question waits until ten minutes after the first step. The app waits a minute longer, for the code of a yes
/// at the very end. A person who takes long at the provider has less of the ten for the answer.
#[tokio::test]
async fn the_whole_way_takes_ten_minutes_at_most() -> Result<()> {
    let server = Server::new().await?;
    let cy = Claims::of("Cy")?;
    for (ago, is_there) in [(0, true), (9 * 60, true), (10 * 60, false)] {
        let began = SystemTime::now() - Duration::from_secs(ago);
        let held = hold(&server, &cy, Admit::Anyone, began).await?;
        assert_eq!(held, Ok(()));
        let question = server.db.app_question(&pending(1), ISSUER).await?;
        assert_eq!(question.is_some(), is_there, "{ago}");
        let elsewhere = server.db.app_question(&pending(1), "other").await?;
        assert!(elsewhere.is_none());
        server.test.run("DELETE FROM sso_app_sign_ins", &[]).await?;
    }
    server.test.close().await
}

/// Whoever could get nothing with a yes is not asked.
#[tokio::test]
async fn nobody_is_asked_who_cannot_be_let_in() -> Result<()> {
    let server = Server::new().await?;
    let ana = server.claims()?;
    let mut nameless = Claims::of("Cy")?;
    nameless.email = None;
    for (claims, admit, why) in [
        (&Claims::of("Cy")?, Admit::Known, SsoFailure::NoAccount),
        (&ana, Admit::Known, SsoFailure::EmailTaken),
        (&ana, Admit::Anyone, SsoFailure::EmailTaken),
        (&nameless, Admit::Anyone, SsoFailure::EmailMissing),
    ] {
        let held = hold(&server, claims, admit, SystemTime::now()).await?;
        assert_eq!(held, Err(why));
        assert_eq!(server.count(WAITING).await?, 0);
    }
    server
        .test
        .run("UPDATE instance_settings SET claimed_at = NULL", &[])
        .await?;
    let held = hold(&server, &ana, Admit::Anyone, SystemTime::now()).await?;
    assert_eq!(held, Err(SsoFailure::SetupRequired));
    server.test.close().await
}

/// The app is just being let in when the provider says that it is over. The logout has to wait and then end the
/// session, also of somebody whose account is made at that moment, who has none that the logout could lock.
#[tokio::test]
async fn a_logout_waits_for_an_app_that_is_just_let_in() -> Result<()> {
    for is_known in [true, false] {
        let server = Server::new().await?;
        let claims = if is_known {
            server.ana.connect(server.test.pool(), ISSUER, None).await?;
            server.claims()?
        } else {
            Claims::of("Cy")?
        };
        says_yes(&server, &claims, Admit::Anyone).await?;
        let mut stop = server.test.pool().begin().await?;
        sqlx::query("LOCK TABLE sso_sessions IN SHARE MODE")
            .execute(&mut *stop)
            .await?;
        let mut tasks: JoinSet<Result<()>> = JoinSet::new();
        let db = server.db.clone();
        tasks.spawn(async move {
            let came = comes(&db, Admit::Anyone, 1).await?;
            let SsoOutcome::Done(_) = came else {
                bail!("{came:?}");
            };
            Ok(())
        });
        still_waits(&server.test, &mut tasks, 1).await?;
        let (db, subject) = (server.db.clone(), claims.subject.clone());
        tasks.spawn(async move {
            let ended = ProviderLogout::SessionOf {
                subject: &subject,
                sid: "sid-1",
            };
            let now = SystemTime::now();
            let count = db.end_provider_sessions(ISSUER, ended, now).await?;
            anyhow::ensure!(count == 1, "it ended {count}");
            Ok(())
        });
        still_waits(&server.test, &mut tasks, 2).await?;
        stop.rollback().await?;
        while let Some(done) = tasks.join_next().await {
            done??;
        }
        assert!(by_secret(&server.db, &secret(1)).await?.is_none());
        assert_eq!(server.count(WAITING).await?, 0);
        server.test.close().await?;
    }
    Ok(())
}

/// One about another session, from another provider, or written before this login leaves the question alone, and
/// the code as well.
#[tokio::test]
async fn a_logout_forgets_only_what_it_is_about() -> Result<()> {
    let server = Server::new().await?;
    let cy = Claims::of("Cy")?;
    let subject = cy.subject.as_str();
    let now = SystemTime::now();
    let earlier = now - Duration::from_secs(100);
    let of_another = ProviderLogout::SessionOf {
        subject,
        sid: "sid-9",
    };
    for (issuer, ended, issued_at, expected) in [
        ("other", ProviderLogout::Session("sid-1"), now, 0),
        (ISSUER, ProviderLogout::Session("sid-9"), now, 0),
        (ISSUER, of_another, now, 0),
        (ISSUER, ProviderLogout::AllOf("nobody"), now, 0),
        (ISSUER, ProviderLogout::Session("sid-1"), earlier, 0),
        (ISSUER, ProviderLogout::Session("sid-1"), now, 1),
        (ISSUER, ProviderLogout::AllOf(subject), now, 1),
    ] {
        for is_answered in [false, true] {
            if is_answered {
                says_yes(&server, &cy, Admit::Anyone).await?;
            } else {
                let held = hold(&server, &cy, Admit::Anyone, SystemTime::now()).await?;
                assert_eq!(held, Ok(()));
            }
            let count = server
                .db
                .end_provider_sessions(issuer, ended, issued_at)
                .await?;
            assert_eq!(count, expected, "{issuer} {ended:?}");
            let left = server.count(WAITING).await?;
            assert_eq!(left, usize::from(expected == 0), "{issuer} {ended:?}");
            server.test.run("DELETE FROM sso_app_sign_ins", &[]).await?;
        }
    }
    server.test.close().await
}
