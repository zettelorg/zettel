//! Signing in as somebody the provider knows.

use std::time::SystemTime;

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{InstanceRole, PasswordSignIn, PasswordState, SsoFailure};
use zettel_db::sso::{Admit, SsoOutcome, SsoRules, SsoSession};
use zettel_db::{AccountSignal, Committed};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::ISSUER;

use super::support::{Claims, Server, by_secret, rules, secret, session, user, why};
use crate::identity::still_waits;
use crate::support::{handle, session_hash};

const ACCOUNTS: &str = "SELECT email FROM users";
const PROVIDER_SESSIONS: &str = "SELECT session_id::text FROM sso_sessions";

#[tokio::test]
async fn somebody_who_is_connected_signs_in_and_a_stranger_does_not() -> Result<()> {
    let server = Server::new().await?;
    let cy = Claims::of("Cy")?;
    let refused = server.sign_in(&cy, Admit::Known, 1).await?;
    assert_eq!(why(refused), Some(SsoFailure::NoAccount));
    assert_eq!(server.count(ACCOUNTS).await?, 2);
    assert!(by_secret(&server.db, &secret(1)).await?.is_none());

    server.ana.connect(server.test.pool(), ISSUER, None).await?;
    let mut ana = server.claims()?;
    ana.email = Some("new@example.org".to_owned().try_into()?);
    ana.name = Some("Other".to_owned().try_into()?);
    assert_eq!(
        user(server.sign_in(&ana, Admit::Known, 1).await?)?,
        server.ana.id
    );
    let found = by_secret(&server.db, &secret(1))
        .await?
        .context("signed in")?;
    let me = server.db.me(&found).await?;
    assert_eq!(
        (me.email.as_str(), me.display_name.as_str()),
        ("ana@example.org", "Ana"),
        "she has both from here, where she made her account"
    );
    let stored = "SELECT concat_ws(' ', i.email, o.sid, o.auth_time IS NULL,
                         s.expires_at - s.created_at, i.last_used_at IS NOT NULL)
                    FROM sso_sessions o JOIN sessions s ON s.id = o.session_id
                    JOIN identities i ON i.subject = o.subject";
    let stored = server.test.texts(stored, &[]).await?;
    assert_eq!(
        stored,
        [Some("new@example.org sid-1 t 7 days t".to_owned())]
    );
    assert_eq!(server.log().await?, [""; 0]);
    server.test.close().await
}

#[tokio::test]
async fn somebody_new_gets_an_account_without_a_password_or_a_workspace() -> Result<()> {
    let server = Server::new().await?;
    let cy = Claims::of("Cy")?;
    let id = user(server.sign_in(&cy, Admit::Anyone, 1).await?)?;
    let found = by_secret(&server.db, &secret(1))
        .await?
        .context("signed in")?;
    let me = server.db.me(&found).await?;
    assert_eq!((me.user_id, me.display_name.as_str()), (id, "Cy"));
    assert_eq!(
        (me.workspaces.len(), me.instance_role),
        (0, InstanceRole::User)
    );
    let (password, _) = server
        .db
        .account_sign_in(&found, ISSUER, PasswordSignIn::Everyone)
        .await?;
    assert_eq!(password, PasswordState::NotSet);
    assert_eq!(server.log().await?, ["sso_account_created Cy"]);

    // The next time they are known.
    assert_eq!(user(server.sign_in(&cy, Admit::Known, 2).await?)?, id);
    assert_eq!(server.log().await?.len(), 1);
    server.test.close().await
}

/// What everybody sees somebody called, after each step.
#[tokio::test]
async fn a_name_from_the_provider_follows_it_until_somebody_changes_it_here() -> Result<()> {
    let server = Server::new().await?;
    let mut cy = Claims::of("Cy")?;
    let id = user(server.sign_in(&cy, Admit::Anyone, 1).await?)?;
    let called = async || {
        let name = "SELECT display_name FROM users WHERE id = $1::uuid";
        let name = server.test.texts(name, &[&id.0.to_string()]).await?;
        name.into_iter().flatten().next().context("no account")
    };
    for (n, says, expected) in [
        (2, Some("Cy Smith"), "Cy Smith"),
        (3, None, "Cy Smith"),
        (4, Some("Cy Jones"), "Cy Jones"),
    ] {
        cy.name = says.map(|name| name.to_owned().try_into()).transpose()?;
        server.sign_in(&cy, Admit::Known, n).await?;
        assert_eq!(called().await?, expected);
    }

    let own = by_secret(&server.db, &secret(4)).await?;
    let own = own.context("signed in")?;
    let change = async |name: &str| {
        let name = name.to_owned().try_into()?;
        anyhow::Ok(server.db.update_profile(&own, &name).await?)
    };
    change("Captain Cy").await?;
    // Also when the provider says for a while what they have chosen here.
    for (n, says) in [
        (5, "Cy Jones"),
        (6, "Cy Smith"),
        (7, "Captain Cy"),
        (8, "Cy Jones-Smith"),
    ] {
        cy.name = Some(says.to_owned().try_into()?);
        server.sign_in(&cy, Admit::Known, n).await?;
        assert_eq!(called().await?, "Captain Cy", "the provider says {says}");
    }
    server.test.close().await
}

/// It cannot tell whether somebody has changed the name before, unless it is the one that the provider says.
#[tokio::test]
async fn an_account_from_before_follows_if_it_has_the_name_of_the_provider() -> Result<()> {
    let server = Server::new().await?;
    let mut others = Vec::new();
    for (n, name) in [(1, "Cy"), (2, "Dee")] {
        let claims = Claims::of(name)?;
        user(server.sign_in(&claims, Admit::Anyone, n).await?)?;
        others.push((n, claims));
    }
    for sql in [
        "UPDATE identities SET name = NULL",
        "UPDATE users SET display_name = 'Deirdre' WHERE display_name = 'Dee'",
    ] {
        server.test.run(sql, &[]).await?;
    }
    for (more, suffix) in [(2, ""), (4, " Smith")] {
        for (n, claims) in &others {
            let mut claims = claims.clone();
            let name = claims.name.as_ref().context("no name")?.as_str();
            claims.name = Some(format!("{name}{suffix}").try_into()?);
            server.sign_in(&claims, Admit::Known, n + more).await?;
        }
    }
    let names = "SELECT display_name FROM users WHERE password_hash IS NULL ORDER BY 1";
    let names: Vec<_> = server.test.texts(names, &[]).await?;
    let names: Vec<_> = names.into_iter().flatten().collect();
    assert_eq!(names, ["Cy Smith", "Deirdre"]);
    server.test.close().await
}

/// Whoever controls the address at the provider must not get into the account here.
#[tokio::test]
async fn an_email_address_never_opens_an_account() -> Result<()> {
    let server = Server::new().await?;
    let mut claims = server.claims()?;
    let refused = server.sign_in(&claims, Admit::Anyone, 1).await?;
    assert_eq!(why(refused), Some(SsoFailure::EmailTaken));
    // Where nobody new gets in, it still says what to do: sign in with the password, then connect.
    let refused = server.sign_in(&claims, Admit::Known, 1).await?;
    assert_eq!(why(refused), Some(SsoFailure::EmailTaken));
    claims.email = None;
    let refused = server.sign_in(&claims, Admit::Known, 1).await?;
    assert_eq!(why(refused), Some(SsoFailure::NoAccount));
    let refused = server.sign_in(&claims, Admit::Anyone, 1).await?;
    assert_eq!(why(refused), Some(SsoFailure::EmailMissing));
    assert_eq!(server.count(ACCOUNTS).await?, 2);
    assert_eq!(server.count("SELECT subject FROM identities").await?, 0);
    assert_eq!(server.count(PROVIDER_SESSIONS).await?, 0);
    assert_eq!(server.log().await?, [""; 0]);
    server.test.close().await
}

/// The setup link makes the first account, and it has a password.
#[tokio::test]
async fn nobody_signs_in_before_the_server_is_claimed() -> Result<()> {
    let test = TestDb::new().await?;
    let (db, cy, token) = (handle(&test), Claims::of("Cy")?, secret(1));
    let refused = db
        .sso_sign_in(&cy.person(), &rules(), Admit::Anyone, session(&token))
        .await?;
    assert_eq!(why(refused), Some(SsoFailure::SetupRequired));
    assert_eq!(test.texts(ACCOUNTS, &[]).await?, []);
    test.close().await
}

/// The account is disabled in another transaction, which the sign-in has to wait for.
#[tokio::test]
async fn a_disabled_account_is_refused_also_when_it_happens_meanwhile() -> Result<()> {
    let server = Server::new().await?;
    server.ana.connect(server.test.pool(), ISSUER, None).await?;
    let mut disabling = server.test.pool().begin().await?;
    sqlx::query("UPDATE users SET disabled_at = now() WHERE id = $1")
        .bind(server.ana.id.0)
        .execute(&mut *disabling)
        .await?;
    let mut signing_in = JoinSet::new();
    signing_in.spawn({
        let (db, claims) = (server.db.clone(), server.claims()?);
        async move {
            let token = secret(1);
            db.sso_sign_in(&claims.person(), &rules(), Admit::Anyone, session(&token))
                .await
        }
    });
    still_waits(&server.test, &mut signing_in, 1).await?;
    disabling.commit().await?;
    let refused = signing_in.join_next().await.context("no task")???;
    assert_eq!(why(refused), Some(SsoFailure::AccountDisabled));
    assert_eq!(server.count(PROVIDER_SESSIONS).await?, 0);
    server.test.close().await
}

/// The account is disconnected, or taken back with a reset, while the sign-in waits for it.
#[tokio::test]
async fn a_connection_that_goes_meanwhile_opens_nothing() -> Result<()> {
    let server = Server::new().await?;
    server.ana.connect(server.test.pool(), ISSUER, None).await?;
    let mut ending = server.test.pool().begin().await?;
    for sql in [
        "SELECT 1 FROM users WHERE id = $1 FOR NO KEY UPDATE",
        "DELETE FROM identities WHERE user_id = $1",
    ] {
        sqlx::query(sql)
            .bind(server.ana.id.0)
            .execute(&mut *ending)
            .await?;
    }
    let mut signing_in = JoinSet::new();
    signing_in.spawn({
        let (db, claims) = (server.db.clone(), server.claims()?);
        async move {
            let token = secret(1);
            db.sso_sign_in(&claims.person(), &rules(), Admit::Known, session(&token))
                .await
        }
    });
    still_waits(&server.test, &mut signing_in, 1).await?;
    ending.commit().await?;
    let refused = signing_in.join_next().await.context("no task")???;
    assert_eq!(why(refused), Some(SsoFailure::EmailTaken));
    assert_eq!(server.count(PROVIDER_SESSIONS).await?, 0);
    server.test.close().await
}

/// A browser that restores its tabs does this.
#[tokio::test]
async fn two_first_sign_ins_at_once_make_one_account_and_two_sessions() -> Result<()> {
    let server = Server::new().await?;
    for round in 0..10 {
        let cy = Claims::of(&format!("Cy{round}"))?;
        let mut both = JoinSet::new();
        for n in 1..=2 {
            let (db, cy) = (server.db.clone(), cy.clone());
            both.spawn(async move {
                let token = secret(10 * round + n);
                db.sso_sign_in(&cy.person(), &rules(), Admit::Anyone, session(&token))
                    .await
            });
        }
        let mut users = Vec::new();
        while let Some(done) = both.join_next().await {
            users.push(user(done??)?);
        }
        assert_eq!(users.len(), 2);
        assert_eq!(users[0], users[1]);
        let count = usize::from(round) + 1;
        assert_eq!(server.count(ACCOUNTS).await?, 2 + count);
        assert_eq!(server.count(PROVIDER_SESSIONS).await?, 2 * count);
        assert_eq!(server.log().await?.len(), count);
    }
    server.test.close().await
}

#[tokio::test]
async fn the_session_the_browser_had_ends_and_no_other() -> Result<()> {
    let server = Server::new().await?;
    let pool = server.test.pool();
    server.ana.connect(pool, ISSUER, None).await?;
    let other = server.ana.elsewhere(pool).await?;
    let (claims, token) = (server.claims()?, secret(1));
    let mut signals = server.db.signals();
    // Whose session it was does not matter: this browser held its secret.
    for replaced in [&server.ana, &server.root] {
        let replaces = session_hash(replaced)?;
        let login = SystemTime::now();
        let new = SsoSession {
            logged_in_at: Some(login),
            replaces: Some(&replaces),
            ..session(&token)
        };
        let done = server
            .db
            .sso_sign_in(&claims.person(), &rules(), Admit::Known, new)
            .await?;
        user(done)?;
        let ended = AccountSignal::SessionEnded(replaced.session);
        assert_eq!(*signals.try_recv()?, Committed::Account(vec![ended]));
        assert!(
            crate::support::session(&server.db, replaced)
                .await?
                .is_none()
        );
        assert!(by_secret(&server.db, &token).await?.is_some());
        server.db.end_session(&token).await?;
        signals.try_recv()?;
    }
    assert!(crate::support::session(&server.db, &other).await?.is_some());

    // A sign-in that is refused leaves the browser as it was.
    let replaces = session_hash(&other)?;
    let new = SsoSession {
        replaces: Some(&replaces),
        ..session(&token)
    };
    let cy = Claims::of("Cy")?;
    let refused = server
        .db
        .sso_sign_in(&cy.person(), &rules(), Admit::Known, new)
        .await?;
    assert!(matches!(refused, SsoOutcome::Refused(_)));
    assert!(crate::support::session(&server.db, &other).await?.is_some());
    server.test.close().await
}

/// One sign-in after the other. What counts is what the provider says each time.
#[tokio::test]
async fn the_group_gives_the_role_and_takes_it_back() -> Result<()> {
    let server = Server::new().await?;
    server.ana.connect(server.test.pool(), ISSUER, None).await?;
    let nobodys = server.claims()?;
    let admins = server.claims()?.in_group();
    let mut similar = server.claims()?;
    similar.groups = vec!["Zettel Admins".to_owned(), "zettel admins ".to_owned()];
    let (granted, revoked) = ("sso_admin_granted Ana", "sso_admin_revoked Ana");
    let mut log = Vec::new();
    for (n, (claims, is_admin, line)) in (1..).zip([
        (&nobodys, false, None),
        (&admins, true, Some(granted)),
        (&admins, true, None),
        (&similar, false, Some(revoked)),
        (&nobodys, false, None),
    ]) {
        user(server.sign_in(claims, Admit::Known, n).await?)?;
        log.extend(line);
        assert_eq!(server.log().await?, log);
        // In the sessions from before as well.
        for earlier in 1..=n {
            let found = by_secret(&server.db, &secret(earlier))
                .await?
                .context("in")?;
            assert_eq!(found.instance_admin().is_some(), is_admin, "{n} {earlier}");
        }
        let by_hand = "SELECT instance_role FROM users WHERE display_name = 'Ana'";
        let by_hand = server.test.texts(by_hand, &[]).await?;
        assert_eq!(by_hand, [Some("user".to_owned())]);
    }

    // Without a group in the settings, nobody is in it.
    let none = SsoRules {
        admin_group: None,
        ..rules()
    };
    let token = secret(9);
    let person = admins.person();
    let signed_in = server
        .db
        .sso_sign_in(&person, &none, Admit::Known, session(&token));
    user(signed_in.await?)?;
    let found = by_secret(&server.db, &token).await?.context("signed in")?;
    assert!(found.instance_admin().is_none());

    // Somebody whom an admin made one stays one, whatever the group says.
    let root = Claims::of("Root")?;
    server
        .root
        .connect(server.test.pool(), ISSUER, None)
        .await?;
    for (n, claims) in (20..).zip([root.clone().in_group(), root]) {
        user(server.sign_in(&claims, Admit::Known, n).await?)?;
        let found = by_secret(&server.db, &secret(n))
            .await?
            .context("signed in")?;
        assert!(found.instance_admin().is_some());
    }
    server.test.close().await
}
