//! Connecting an account that exists.

use anyhow::{Context as _, Result};
use axum::http::StatusCode;
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, ConnectionId, InstanceRole, PasswordSignIn, PendingConnection};
use zettel_oidc_mock::Persona;
use zettel_server::Config;
use zettel_test_support::fixtures::{Actor, PASSWORD};

use super::rig::{Browser, CONNECT, Rig, START, landed, link, sign_in};

const IDENTITIES: &str = "SELECT subject FROM identities";

fn admins_only(config: &mut Config) {
    config.password_sign_in = PasswordSignIn::Admins;
}

fn password_link(password: &str) -> Value {
    json!({ "purpose": "password_link", "email": "ana@example.org", "password": password })
}

#[tokio::test]
async fn an_account_is_connected_after_a_yes_to_both_addresses() -> Result<()> {
    let rig = Rig::new().await?;
    let mut browser = Browser::of(&rig.ana);
    let answer = rig.go(&mut browser, link(), &rig.who).await?;
    assert_eq!(landed(&answer)?, "/connect");
    assert_eq!(rig.count(IDENTITIES).await?, 0);
    let mut question: Value = browser.get(&rig.app, CONNECT).await?.json()?;
    let id = question["id"].take();
    assert!(id.is_string(), "{id}");
    assert_eq!(
        question,
        json!({
            "id": null,
            "kind": "link",
            "provider": "authentik",
            "provider_email": "ana@example.test",
            "account_email": "ana@example.org",
            "replaces_unused": false,
        })
    );
    let answer = rig.say_yes(&mut browser).await?;
    assert_eq!(answer.status, StatusCode::NO_CONTENT);
    assert!(!browser.cookies.kept.contains_key("zettel_sso_connect"));
    assert_eq!(rig.count(IDENTITIES).await?, 1);
    assert!(rig.me(&mut browser).await?.is_some());

    let mut other = Browser::default();
    let answer = rig.go(&mut other, sign_in("/"), &rig.who).await?;
    assert_eq!(landed(&answer)?, "/");
    let me = rig.me(&mut other).await?.context("signed in")?;
    assert_eq!(me.user_id, rig.ana.id);
    rig.db.close().await
}

#[tokio::test]
async fn a_yes_from_somewhere_else_or_to_something_else_connects_nothing() -> Result<()> {
    let rig = Rig::new().await?;
    let mut browser = Browser::of(&rig.ana);
    rig.go(&mut browser, link(), &rig.who).await?;
    let pending = browser.cookies.kept["zettel_sso_connect"].clone();

    let mut nobody = Browser::default();
    let with = |actor: &Actor| {
        let mut browser = Browser::of(actor);
        let name = "zettel_sso_connect".to_owned();
        browser.cookies.kept.insert(name, pending.clone());
        browser
    };
    let mut signed_out = with(&rig.ana);
    signed_out.cookies.kept.remove("zettel_session");
    let elsewhere = rig.ana.elsewhere(rig.db.pool()).await?;
    let question: PendingConnection = browser.get(&rig.app, CONNECT).await?.json()?;
    let yes = || super::rig::yes(question.id);
    for (case, browser, body, expected) in [
        (
            "no cookie",
            &mut nobody,
            yes(),
            (404, ApiErrorCode::NotFound),
        ),
        (
            "signed out",
            &mut signed_out,
            yes(),
            (401, ApiErrorCode::Unauthenticated),
        ),
        (
            "another session",
            &mut with(&elsewhere),
            yes(),
            (401, ApiErrorCode::Unauthenticated),
        ),
        (
            "another account",
            &mut with(&rig.root),
            yes(),
            (401, ApiErrorCode::Unauthenticated),
        ),
        (
            "another question",
            &mut with(&rig.ana),
            super::rig::yes(ConnectionId::generate()),
            (404, ApiErrorCode::NotFound),
        ),
    ] {
        let answer = browser.post(&rig.app, CONNECT, body).await?;
        assert_eq!(answer.refused_as()?, expected, "{case}");
        assert_eq!(rig.count(IDENTITIES).await?, 0, "{case}");
    }

    let answer = browser.delete(&rig.app, CONNECT).await?;
    assert_eq!(answer.status, StatusCode::NO_CONTENT);
    let answer = with(&rig.ana).get(&rig.app, CONNECT).await?;
    assert_eq!(answer.refused_as()?, (404, ApiErrorCode::NotFound));
    let answer = browser.delete(&rig.app, CONNECT).await?;
    assert_eq!(
        answer.status,
        StatusCode::NO_CONTENT,
        "also when there is none"
    );
    rig.db.close().await
}

#[tokio::test]
async fn somebody_who_is_connected_elsewhere_is_told_so() -> Result<()> {
    let rig = Rig::new().await?;
    rig.connect(&rig.root, &rig.who).await?;
    let answer = rig.go(&mut Browser::of(&rig.ana), link(), &rig.who).await?;
    assert_eq!(landed(&answer)?, "/account/security?sso=already_linked");
    rig.db.close().await
}

/// Signing out while at the provider ends the attempt.
#[tokio::test]
async fn an_attempt_to_connect_ends_with_its_session() -> Result<()> {
    let rig = Rig::new().await?;
    let mut browser = Browser::of(&rig.ana);
    let back = rig.at_provider(&mut browser, link(), &rig.who).await?;
    let out = "/api/auth/logout";
    browser.post(&rig.app, out, Value::Null).await?;
    let answer = browser.follow(&rig.app, &back).await?;
    assert_eq!(landed(&answer)?, "/login?sso=expired");
    rig.db.close().await
}

/// Under the policy for admins, a password leads its owner to a connection, and only there.
#[tokio::test]
async fn a_password_that_no_longer_signs_in_connects_the_account() -> Result<()> {
    let rig = Rig::with(admins_only).await?;
    let mut browser = Browser::default();
    let answer = browser
        .post(&rig.app, START, password_link("wrong password"))
        .await?;
    let wrong = (401, ApiErrorCode::InvalidCredentials);
    assert_eq!(answer.refused_as()?, wrong);

    let answer = rig
        .go(&mut browser, password_link(PASSWORD), &rig.who)
        .await?;
    assert_eq!(landed(&answer)?, "/connect");
    assert!(rig.me(&mut browser).await?.is_none(), "not before the yes");
    let question: Value = browser.get(&rig.app, CONNECT).await?.json()?;
    assert_eq!(question["kind"], "sign_in");
    let answer = rig.say_yes(&mut browser).await?;
    assert_eq!(answer.status, StatusCode::NO_CONTENT);
    let me = rig.me(&mut browser).await?.context("signed in")?;
    assert_eq!(me.user_id, rig.ana.id);

    // Only whoever knows the password learns that the account is connected.
    let mut stranger = Browser::default();
    let answer = stranger
        .post(&rig.app, START, password_link("wrong password"))
        .await?;
    assert_eq!(answer.refused_as()?, wrong);
    let answer = stranger
        .post(&rig.app, START, password_link(PASSWORD))
        .await?;
    assert_eq!(answer.refused_as()?, (409, ApiErrorCode::Conflict));
    rig.db.close().await
}

/// It is a way to try passwords, so it counts like signing in.
#[tokio::test]
async fn guessing_a_password_this_way_has_the_same_limit() -> Result<()> {
    let rig = Rig::with(admins_only).await?;
    let mut browser = Browser::default();
    let mut last = None;
    for _ in 0..11 {
        let answer = browser
            .post(&rig.app, START, password_link("wrong password"))
            .await?;
        last = Some(answer.refused_as()?);
    }
    assert_eq!(last, Some((429, ApiErrorCode::RateLimited)));
    let body = json!({ "email": "ana@example.org", "password": PASSWORD, "kind": "browser" });
    let answer = browser.post(&rig.app, "/api/auth/login", body).await?;
    assert_eq!(answer.refused_as()?, (429, ApiErrorCode::RateLimited));
    rig.db.close().await
}

/// The question belongs to one account and one person. A second person cannot take its place.
#[tokio::test]
async fn a_new_question_replaces_the_old_one_in_the_browser() -> Result<()> {
    let rig = Rig::new().await?;
    let cy = Actor::create(rig.db.pool(), "Cy", InstanceRole::User).await?;
    let mut browser = Browser::of(&cy);
    let mut first = Persona::new("one");
    first.email = "not an address".to_owned();
    rig.go(&mut browser, link(), &first).await?;
    let question: Value = browser.get(&rig.app, CONNECT).await?.json()?;
    assert_eq!(
        question["provider_email"],
        Value::Null,
        "nobody could read it"
    );
    rig.go(&mut browser, link(), &rig.who).await?;
    let question: Value = browser.get(&rig.app, CONNECT).await?.json()?;
    assert_eq!(question["provider_email"], "ana@example.test");
    rig.db.close().await
}

/// One tab asks about Ana's account, and later another one about the family's, with the same person at the
/// provider. The browser holds the secret of the second question only. A yes in the first tab must not
/// answer that one.
#[tokio::test]
async fn a_yes_in_an_older_tab_does_not_answer_the_newer_question() -> Result<()> {
    let rig = Rig::with(admins_only).await?;
    Actor::create(rig.db.pool(), "Family", InstanceRole::User).await?;
    let family = json!({
        "purpose": "password_link", "email": "family@example.org", "password": PASSWORD,
    });
    let mut browser = Browser::default();
    rig.go(&mut browser, password_link(PASSWORD), &rig.who)
        .await?;
    let first: PendingConnection = browser.get(&rig.app, CONNECT).await?.json()?;
    rig.go(&mut browser, family, &rig.who).await?;
    let second: PendingConnection = browser.get(&rig.app, CONNECT).await?.json()?;
    assert_eq!(first.provider_email, second.provider_email);
    assert_ne!(first.id, second.id);

    let answer = browser
        .post(&rig.app, CONNECT, super::rig::yes(first.id))
        .await?;
    assert_eq!(answer.refused_as()?, (404, ApiErrorCode::NotFound));
    assert_eq!(rig.count(IDENTITIES).await?, 0);
    assert!(rig.me(&mut browser).await?.is_none());

    let answer = rig.say_yes(&mut browser).await?;
    assert_eq!(answer.status, StatusCode::NO_CONTENT);
    let me = rig.me(&mut browser).await?.context("signed in")?;
    assert_eq!(me.email.as_str(), "family@example.org");
    rig.db.close().await
}
