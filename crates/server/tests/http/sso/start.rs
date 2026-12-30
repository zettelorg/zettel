//! Leaving for the provider.

use anyhow::Result;
use axum::http::{Method, StatusCode, header};
use serde_json::json;
use zettel_api::{ApiErrorCode, PasswordSignIn, SignInMethods, SsoRedirect};
use zettel_oidc_mock::{Endpoint, Misbehaviour, Trouble};
use zettel_server::sso::AutoRedirect;
use zettel_server::{Config, PublicUrl};

use super::rig::{Browser, CALLBACK, Rig, SCOPES, START, again, link, settings, sign_in};
use crate::support::App;

#[tokio::test]
async fn an_attempt_gets_a_cookie_of_its_own() -> Result<()> {
    let rig = Rig::new().await?;
    let answer = rig
        .app
        .call(Method::POST, START)
        .json(sign_in("/w/family").to_string())
        .send()
        .await?;
    let cookie = answer.headers[header::SET_COOKIE].to_str()?.to_owned();
    let SsoRedirect { url } = answer.json()?;
    assert!(url.starts_with(rig.provider.issuer()), "{url}");
    let state = url.split("state=").nth(1).unwrap_or_default();
    let (name, rest) = cookie.split_once('=').unwrap_or_default();
    assert_eq!(name, format!("zettel_sso_{}", &state[..8]));
    let (secret, attributes) = rest.split_once(';').unwrap_or_default();
    assert_eq!(attributes, " Path=/; Max-Age=600; HttpOnly; SameSite=Lax");
    assert!(!url.contains(secret), "the secret stays in the browser");
    rig.db.close().await
}

#[tokio::test]
async fn over_https_the_cookie_cannot_come_from_a_sibling() -> Result<()> {
    let mut address = None;
    let rig = Rig::with(|config| {
        address = PublicUrl::parse("https://notes.example.org").ok();
        config.public_url = address.clone().unwrap_or_else(|| config.public_url.clone());
    })
    .await?;
    let answer = rig
        .app
        .call(Method::POST, START)
        .json(sign_in("/").to_string())
        .send()
        .await?;
    let cookie = answer.headers[header::SET_COOKIE].to_str()?;
    assert!(cookie.starts_with("__Host-zettel_sso_"), "{cookie}");
    assert!(cookie.ends_with("; Secure"), "{cookie}");
    rig.db.close().await
}

#[tokio::test]
async fn a_new_login_is_asked_for_where_it_is_needed() -> Result<()> {
    let rig = Rig::new().await?;
    let mut browser = Browser::of(&rig.ana);
    for (purpose, fresh) in [(sign_in("/"), false), (again(), true), (link(), true)] {
        let answer = browser.post(&rig.app, START, purpose.clone()).await?;
        let SsoRedirect { url } = answer.json()?;
        assert_eq!(url.contains("max_age=30"), fresh, "{purpose}");
    }
    assert_eq!(browser.attempts().len(), 3);
    rig.db.close().await
}

#[tokio::test]
async fn what_cannot_work_is_refused_before_somebody_leaves() -> Result<()> {
    let rig = Rig::new().await?;
    let mut nobody = Browser::default();
    let answer = nobody.post(&rig.app, START, link()).await?;
    assert_eq!(answer.refused_as()?, (401, ApiErrorCode::Unauthenticated));

    let old = "UPDATE sessions SET created_at = now() - interval '16 minutes'";
    rig.db.run(old, &[]).await?;
    let answer = Browser::of(&rig.ana).post(&rig.app, START, link()).await?;
    assert_eq!(answer.refused_as()?, (403, ApiErrorCode::Reauthenticate));

    for (uri, body, expected) in [
        (
            "/api/auth/sso/other/start",
            sign_in("/"),
            (404, ApiErrorCode::NotFound),
        ),
        (
            START,
            sign_in("https://evil.test"),
            (400, ApiErrorCode::BadRequest),
        ),
        // Passwords sign everybody in here.
        (
            START,
            json!({ "purpose": "password_link", "email": "ana@example.org", "password": "x" }),
            (409, ApiErrorCode::Conflict),
        ),
    ] {
        let answer = nobody.post(&rig.app, uri, body).await?;
        assert_eq!(answer.refused_as()?, expected, "{uri}");
    }
    let without = App::new(&rig.db);
    let answer = nobody.post(&without, START, sign_in("/")).await?;
    assert_eq!(answer.refused_as()?, (404, ApiErrorCode::NotFound));
    assert_eq!(rig.count("SELECT purpose FROM sso_attempts").await?, 0);
    rig.db.close().await
}

/// Somebody opened the server by its address in the network, say. They would come back to another
/// name, where their cookie is not.
#[tokio::test]
async fn under_another_name_it_says_where_to_go() -> Result<()> {
    let rig = Rig::new().await?;
    for (origin, status) in [
        ("http://localhost:8080", 200),
        ("http://192.168.1.5:8080", 400),
        ("null", 400),
    ] {
        let call = rig.app.call(Method::POST, START);
        let call = call.header(header::ORIGIN, origin);
        let answer = call.json(sign_in("/").to_string()).send().await?;
        assert_eq!(answer.status.as_u16(), status, "{origin}");
        if status == 400 {
            let message = answer.error()?.message;
            assert!(message.contains("http://localhost:8080"), "{message}");
        }
    }
    rig.db.close().await
}

#[tokio::test]
async fn a_provider_that_is_down_is_unavailable_and_nothing_else_is() -> Result<()> {
    let rig = Rig::new().await?;
    rig.provider.misbehave(Misbehaviour::Down);
    let mut browser = Browser::default();
    let answer = browser.post(&rig.app, START, sign_in("/")).await?;
    assert_eq!(answer.refused_as()?, (503, ApiErrorCode::Unavailable));
    assert!(browser.cookies.kept.is_empty());
    let methods = browser.get(&rig.app, "/api/auth/methods").await?;
    assert_eq!(methods.status, StatusCode::OK);
    assert!(rig.me(&mut Browser::of(&rig.ana)).await?.is_some());
    rig.db.close().await
}

#[tokio::test]
async fn the_sign_in_page_learns_what_there_is_without_waiting() -> Result<()> {
    let rig = Rig::with(|config| {
        config.password_sign_in = PasswordSignIn::Admins;
        if let Some(sso) = &mut config.sso {
            sso.auto_redirect = AutoRedirect::On;
        }
    })
    .await?;
    let hangs = Misbehaviour::At(Endpoint::Discovery, Trouble::Hangs);
    rig.provider.misbehave(hangs);
    let mut browser = Browser::default();
    let methods = tokio::time::timeout(
        std::time::Duration::from_secs(1),
        browser.get(&rig.app, "/api/auth/methods"),
    );
    let methods = methods.await??;
    let shown: serde_json::Value = methods.json()?;
    assert_eq!(
        shown,
        json!({
            "password": "admins",
            "new_accounts": "invited",
            "providers": [{ "key": "oidc", "name": "authentik", "sign_out_url": null }],
            "redirect_to": "oidc",
        })
    );
    rig.provider.behave();
    browser.post(&rig.app, START, sign_in("/")).await?;
    let methods: SignInMethods = browser.get(&rig.app, "/api/auth/methods").await?.json()?;
    let url = methods.providers[0]
        .sign_out_url
        .clone()
        .unwrap_or_default();
    assert!(url.contains("/end-session/?client_id="), "{url}");

    let without = App::new(&rig.db);
    let shown: SignInMethods = browser.get(&without, "/api/auth/methods").await?.json()?;
    assert_eq!((shown.providers, shown.redirect_to), (vec![], None));
    rig.db.close().await
}

/// The address the provider sends people back to is a setting. A request cannot change it.
#[tokio::test]
async fn the_host_header_changes_no_address() -> Result<()> {
    let rig = Rig::new().await?;
    let call = rig.app.call(Method::POST, START);
    let call = call.header(header::HOST, "evil.test");
    let answer = call
        .header("x-forwarded-host".parse()?, "evil.test")
        .json(sign_in("/").to_string())
        .send()
        .await?;
    let SsoRedirect { url } = answer.json()?;
    assert!(!url.contains("evil"), "{url}");
    let own = Config::for_tests().public_url.link(CALLBACK);
    assert!(settings(&rig.provider, &own, SCOPES).is_ok());
    let encoded = own.replace(':', "%3A").replace('/', "%2F");
    assert!(url.contains(&encoded), "{url}");

    let back = rig.app.call(Method::GET, CALLBACK);
    let answer = back.header(header::HOST, "evil.test").send().await?;
    let location = answer.headers[header::LOCATION].to_str()?;
    assert_eq!(location, "http://localhost:8080/login?sso=expired");
    rig.db.close().await
}
