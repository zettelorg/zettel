//! Signing in and out.

use anyhow::Result;
use axum::http::{Method, StatusCode, header};
use serde_json::json;
use zettel_api::{ApiErrorCode, Me, PasswordSignIn};
use zettel_server::{Config, PublicUrl};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{PASSWORD, World};

use super::{busy_and_not, cookie_from, is_signed_in, is_still_signed_in, sign_in, typed};
use crate::support::App;

#[tokio::test]
async fn the_right_password_signs_in_with_a_new_cookie() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let app = App::new(&db);
    let answer = sign_in(&app, &world.both.email.to_uppercase(), PASSWORD).await?;
    assert_eq!(answer.status, StatusCode::OK);
    let me: Me = answer.json()?;
    assert_eq!(me.user_id, world.both.id);
    let slugs: Vec<&str> = me.workspaces.iter().map(|w| w.slug.as_str()).collect();
    assert_eq!(slugs, ["a", "b"]);
    let cookie = cookie_from(&answer)?;
    assert_ne!(cookie, world.both.cookie());
    assert!(is_signed_in(&app, &cookie).await?);
    assert!(is_still_signed_in(&app, &world.both).await?);

    // From a browser that is signed in, as somebody else.
    let guest = &world.a.guest;
    let call = app.call(Method::POST, "/api/auth/login").cookie(guest);
    let again = call.json(typed(&world.both.email, PASSWORD)).send().await?;
    assert_eq!(again.status, StatusCode::OK);
    assert!(!is_still_signed_in(&app, guest).await?);
    assert!(is_signed_in(&app, &cookie).await?);
    db.close().await
}

#[tokio::test]
async fn over_https_the_cookie_is_for_https_only() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let config = Config {
        public_url: PublicUrl::parse("https://notes.example.org")?,
        ..Config::for_tests()
    };
    let answer = sign_in(&App::with_config(&db, config), &world.both.email, PASSWORD).await?;
    let cookie = answer.headers[header::SET_COOKIE].to_str()?;
    assert!(cookie.starts_with("__Host-zettel_session="), "no prefix");
    assert!(cookie.ends_with("; Secure"), "not secure");
    db.close().await
}

/// Nobody learns which addresses have an account.
#[tokio::test]
async fn every_failure_looks_the_same() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let app = App::new(&db);
    let (disabled, passwordless) = (&world.a.member, &world.a.guest);
    let disable = "UPDATE users SET disabled_at = now() WHERE id = $1::uuid";
    db.run(disable, &[&disabled.id.0.to_string()]).await?;
    let forget = "UPDATE users SET password_hash = NULL WHERE id = $1::uuid";
    db.run(forget, &[&passwordless.id.0.to_string()]).await?;
    let sessions = "SELECT count(*)::text FROM sessions";
    let before = db.texts(sessions, &[]).await?;

    let mut bodies = Vec::new();
    for (email, password) in [
        (world.both.email.as_str(), "wrong horse"),
        (&world.both.email, ""),
        ("nobody@example.org", PASSWORD),
        (&disabled.email, PASSWORD),
        (&disabled.email, "wrong horse"),
        (&passwordless.email, PASSWORD),
    ] {
        let answer = sign_in(&app, email, password).await?;
        let refused = answer.refused_as()?;
        assert_eq!(refused, (401, ApiErrorCode::InvalidCredentials), "{email}");
        assert!(!answer.headers.contains_key(header::SET_COOKIE));
        bodies.push(answer.body);
    }
    bodies.dedup();
    assert_eq!(bodies.len(), 1, "{bodies:?}");
    assert_eq!(db.texts(sessions, &[]).await?, before);
    db.close().await
}

/// A wrong password still gets the answer that tells nothing.
#[tokio::test]
async fn under_the_policy_for_admins_only_they_sign_in_with_a_password() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let config = Config {
        password_sign_in: PasswordSignIn::Admins,
        ..Config::for_tests()
    };
    let app = App::with_config(&db, config);
    let (root, ana) = (&world.instance_admin.email, &world.both.email);
    assert_eq!(sign_in(&app, root, PASSWORD).await?.status, StatusCode::OK);
    let off = sign_in(&app, ana, PASSWORD).await?;
    assert_eq!(off.refused_as()?, (403, ApiErrorCode::PasswordSignInOff));
    assert!(!off.headers.contains_key(header::SET_COOKIE));
    for email in [root, ana, "nobody@example.org"] {
        let wrong = sign_in(&app, email, "wrong horse").await?;
        let refused = wrong.refused_as()?;
        assert_eq!(refused, (401, ApiErrorCode::InvalidCredentials), "{email}");
    }
    db.close().await
}

/// Otherwise the time of the answer would tell what the answer does not.
#[tokio::test]
async fn an_address_without_an_account_costs_a_hash_as_well() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let disable = "UPDATE users SET disabled_at = now() WHERE id = $1::uuid";
    db.run(disable, &[&world.a.member.id.0.to_string()]).await?;
    let app = App::that_cannot_hash(&db);
    for email in [
        &world.both.email,
        &world.a.member.email,
        "nobody@example.org",
    ] {
        let answer = sign_in(&app, email, PASSWORD).await?;
        assert_eq!(answer.refused_as()?, (429, ApiErrorCode::RateLimited));
    }
    db.close().await
}

#[tokio::test]
async fn the_11th_wrong_password_has_to_wait_and_other_accounts_do_not() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let app = App::new(&db);
    let (ana, ben) = (&world.a.owner.email, &world.a.admin.email);
    for _ in 0..9 {
        let wrong = sign_in(&app, ana, "wrong horse").await?;
        assert_eq!(wrong.refused_as()?.0, 401);
    }
    // One that is right does not count.
    for _ in 0..2 {
        assert_eq!(sign_in(&app, ana, PASSWORD).await?.status, StatusCode::OK);
    }
    assert_eq!(sign_in(&app, ana, "wrong horse").await?.status, 401);
    // Not even the right one is looked at now.
    for password in ["wrong horse", PASSWORD] {
        let refused = sign_in(&app, ana, password).await?;
        assert_eq!(refused.refused_as()?, (429, ApiErrorCode::RateLimited));
        let wait: u64 = refused.headers[header::RETRY_AFTER].to_str()?.parse()?;
        assert!((1..=90).contains(&wait), "{wait}");
    }
    assert_eq!(sign_in(&app, ben, "wrong horse").await?.status, 401);
    assert_eq!(sign_in(&app, ben, PASSWORD).await?.status, StatusCode::OK);
    db.close().await
}

#[tokio::test]
async fn signing_out_ends_the_session_and_clears_the_cookie() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let app = App::new(&db);
    let ana = &world.both;
    let junk = format!("zettel_session={}", "0".repeat(64));
    for cookie in [Some(ana.cookie()), Some(ana.cookie()), Some(junk), None] {
        let mut call = app.call(Method::POST, "/api/auth/logout");
        if let Some(cookie) = &cookie {
            call = call.header(header::COOKIE, cookie);
        }
        let answer = call.send().await?;
        assert_eq!(answer.status, StatusCode::NO_CONTENT);
        let cleared = answer.headers[header::SET_COOKIE].to_str()?;
        assert!(
            cleared.starts_with("zettel_session=;") && cleared.contains("Max-Age=0"),
            "{cleared}"
        );
        assert!(!is_still_signed_in(&app, ana).await?);
    }
    assert!(is_still_signed_in(&app, &world.outsider).await?);
    db.close().await
}

/// Nothing was tried, so somebody who signs in during a flood does not use up their attempts.
#[tokio::test]
async fn a_server_that_is_too_busy_to_check_does_not_count_the_attempt() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let (busy, app) = busy_and_not(&db);
    let ana = &world.both.email;
    for _ in 0..12 {
        let answer = sign_in(&busy, ana, PASSWORD).await?;
        assert_eq!(answer.refused_as()?, (429, ApiErrorCode::RateLimited));
    }
    assert_eq!(sign_in(&app, ana, PASSWORD).await?.status, StatusCode::OK);
    db.close().await
}

#[tokio::test]
async fn the_command_line_says_so_and_gets_a_shorter_session() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let app = App::new(&db);
    for (kind, hours) in [("browser", "4320"), ("command_line", "12")] {
        db.run("DELETE FROM sessions", &[]).await?;
        let email = &world.a.guest.email;
        let body = json!({ "email": email, "password": PASSWORD, "kind": kind });
        let call = app.call(Method::POST, "/api/auth/login");
        let answer = call.json(body.to_string()).send().await?;
        assert_eq!(answer.status, StatusCode::OK);
        let lasts =
            "SELECT (extract(epoch FROM expires_at - created_at) / 3600)::int::text FROM sessions";
        assert_eq!(
            db.texts(lasts, &[]).await?,
            [Some(hours.to_owned())],
            "{kind}"
        );
    }
    db.close().await
}
