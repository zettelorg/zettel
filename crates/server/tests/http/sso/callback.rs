//! Coming back from the provider.

use std::io::Write;
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Context as _, Result, ensure};
use axum::http::{StatusCode, header};
use serde_json::json;
use zettel_api::{InstanceRole, NewAccounts};
use zettel_oidc_mock::{Endpoint, Misbehaviour, Persona, Trouble};

use super::rig::{Browser, CALLBACK, GROUP, Rig, again, landed, link, sign_in};

const SESSIONS: &str = "SELECT session_id::text FROM sso_sessions";

#[tokio::test]
async fn the_whole_way_ends_signed_in_where_it_was_meant_to() -> Result<()> {
    let rig = Rig::new().await?;
    rig.connect(&rig.ana, &rig.who).await?;
    let mut browser = Browser::default();
    let answer = rig
        .go(&mut browser, sign_in("/w/family?q=1"), &rig.who)
        .await?;
    assert_eq!(landed(&answer)?, "/w/family?q=1");
    let cookies: Vec<&str> = answer
        .headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|line| line.to_str().ok())
        .collect();
    assert_eq!(cookies.len(), 2, "one is taken back and one is given");
    assert!(browser.attempts().is_empty());
    let me = rig.me(&mut browser).await?.context("signed in")?;
    assert_eq!(
        (me.user_id, me.instance_role),
        (rig.ana.id, InstanceRole::User)
    );
    rig.db.close().await
}

/// Nothing is asked of the provider for a callback that does not belong to the browser.
#[tokio::test]
async fn a_callback_works_once_and_only_in_the_browser_that_left() -> Result<()> {
    let rig = Rig::new().await?;
    rig.connect(&rig.ana, &rig.who).await?;
    let mut browser = Browser::default();
    let back = rig
        .at_provider(&mut browser, sign_in("/"), &rig.who)
        .await?;
    let (_, query) = back.split_once('?').context("no query")?;
    let state = query.split("state=").nth(1).context("no state")?;

    let mut stranger = Browser::default();
    rig.at_provider(&mut stranger, sign_in("/"), &rig.who)
        .await?;
    // The name of the cookie is in the address, so somebody can choose it, but not its value.
    let mut forger = stranger.clone();
    let value = stranger.cookies.values().next().context("no cookie")?;
    let name = format!("zettel_sso_{}", &state[..8]);
    forger.cookies.insert(name, value.clone());
    let changed = back.replace(state, &format!("{}AAAA", &state[..state.len() - 4]));
    for (case, browser, address) in [
        ("no cookie", &mut Browser::default(), &back),
        ("another attempt's cookie", &mut stranger, &back),
        ("a forged cookie", &mut forger, &back),
        ("another state", &mut browser.clone(), &changed),
    ] {
        let answer = browser.follow(&rig.app, address).await?;
        assert_eq!(landed(&answer)?, "/login?sso=expired", "{case}");
    }
    assert_eq!(rig.provider.requests().token, 0);

    let mut copy = browser.clone();
    let answer = browser.follow(&rig.app, &back).await?;
    assert_eq!(landed(&answer)?, "/");
    let answer = copy.follow(&rig.app, &back).await?;
    assert_eq!(landed(&answer)?, "/login?sso=expired");
    assert_eq!(rig.provider.requests().token, 1);
    assert_eq!(rig.count(SESSIONS).await?, 1);
    rig.db.close().await
}

#[tokio::test]
async fn two_tabs_can_sign_in_at_once() -> Result<()> {
    let rig = Rig::new().await?;
    rig.connect(&rig.ana, &rig.who).await?;
    let mut browser = Browser::default();
    let one = rig
        .at_provider(&mut browser, sign_in("/w/one"), &rig.who)
        .await?;
    let two = rig
        .at_provider(&mut browser, sign_in("/w/two"), &rig.who)
        .await?;
    assert_eq!(landed(&browser.follow(&rig.app, &one).await?)?, "/w/one");
    assert_eq!(landed(&browser.follow(&rig.app, &two).await?)?, "/w/two");
    assert!(rig.me(&mut browser).await?.is_some());
    assert_eq!(
        rig.count(SESSIONS).await?,
        1,
        "the second took the first one's place"
    );
    rig.db.close().await
}

/// A person must not end on a page of JSON.
#[tokio::test]
async fn whatever_is_wrong_the_answer_is_a_redirect() -> Result<()> {
    let rig = Rig::new().await?;
    let long = format!("?code={0}&state={0}", "a".repeat(10_000));
    for query in [
        "",
        "?",
        "?code",
        "?state=",
        "?code=%ff%fe&state=%ff%fe%ff%fe%ff%fe%ff%fe%ff",
        "?state=a%0d%0ab%3b%20c%3dd&code=x",
        "?state=aaaaaaaa&state=bbbbbbbb",
        "?error=access_denied",
        &long,
    ] {
        let answer = rig.app.get(&format!("{CALLBACK}{query}")).await?;
        assert_eq!(landed(&answer)?, "/login?sso=expired", "{query:.40}");
        assert!(!answer.headers.contains_key(header::SET_COOKIE));
    }
    for path in ["other", "%ff", "OIDC", "oidc%20"] {
        let answer = rig
            .app
            .get(&format!("/api/auth/sso/{path}/callback?state=x"))
            .await?;
        assert_eq!(landed(&answer)?, "/login?sso=expired", "{path}");
    }

    let mut browser = Browser::default();
    let back = rig
        .at_provider(&mut browser, sign_in("/"), &rig.who)
        .await?;
    rig.db.pool().close().await;
    let answer = browser.follow(&rig.app, &back).await?;
    assert_eq!(landed(&answer)?, "/login?sso=server_trouble");
    rig.db.close().await
}

/// The provider says no, or says nothing that can be used.
#[tokio::test]
async fn each_failure_has_a_word_of_our_own() -> Result<()> {
    let rig = Rig::new().await?;
    rig.connect(&rig.ana, &rig.who).await?;
    let html = "error=%3Cb%20src%3Dx%3E".to_owned() + &"x".repeat(3000);
    for (instead_of_code, page) in [
        ("error=access_denied&error_description=EVIL", "cancelled"),
        ("error=server_error", "provider_unavailable"),
        (html.as_str(), "provider_refused"),
        ("code=wrong", "provider_refused"),
        ("nothing=1", "provider_refused"),
    ] {
        let mut browser = Browser::default();
        let back = rig
            .at_provider(&mut browser, sign_in("/"), &rig.who)
            .await?;
        let state = back.split("state=").nth(1).context("no state")?;
        let address = format!("http://localhost:8080{CALLBACK}?{instead_of_code}&state={state}");
        let answer = browser.follow(&rig.app, &address).await?;
        assert_eq!(landed(&answer)?, format!("/login?sso={page}"));
        let shown = format!("{answer:?}");
        assert!(
            !shown.contains("src=x") && !shown.contains("EVIL"),
            "{shown}"
        );
        assert!(browser.attempts().is_empty(), "the attempt is over");
        assert!(rig.me(&mut browser).await?.is_none());
    }
    for (rule, page) in [
        (Misbehaviour::ForeignKey, "provider_refused"),
        (
            Misbehaviour::At(Endpoint::Token, Trouble::Status(503, String::new())),
            "provider_unavailable",
        ),
        (
            Misbehaviour::CallbackIssuer("https://evil.test/".to_owned()),
            "provider_refused",
        ),
    ] {
        rig.provider.behave();
        rig.provider.misbehave(rule.clone());
        let mut browser = Browser::default();
        let answer = rig.go(&mut browser, sign_in("/"), &rig.who).await?;
        assert_eq!(landed(&answer)?, format!("/login?sso={page}"), "{rule:?}");
    }
    assert_eq!(rig.count(SESSIONS).await?, 0);
    rig.db.close().await
}

#[tokio::test]
async fn a_provider_that_never_answers_is_given_up() -> Result<()> {
    let rig = Rig::new().await?;
    let mut browser = Browser::default();
    let back = rig
        .at_provider(&mut browser, sign_in("/"), &rig.who)
        .await?;
    let hangs = Misbehaviour::At(Endpoint::Token, Trouble::Hangs);
    rig.provider.misbehave(hangs);
    let answer = browser.follow(&rig.app, &back).await?;
    assert_eq!(landed(&answer)?, "/login?sso=provider_unavailable");
    rig.db.close().await
}

#[tokio::test]
async fn a_stranger_gets_in_only_where_the_settings_say_so() -> Result<()> {
    for (new_accounts, page) in [
        (NewAccounts::Invited, "/login?sso=no_account"),
        (NewAccounts::Anyone, "/w/family"),
    ] {
        let rig = Rig::with(|config| {
            if let Some(sso) = &mut config.sso {
                sso.new_accounts = new_accounts;
            }
        })
        .await?;
        let mut cy = Persona::new("cy");
        cy.name = "\u{202e}".to_owned();
        let mut browser = Browser::default();
        let answer = rig.go(&mut browser, sign_in("/w/family"), &cy).await?;
        assert_eq!(landed(&answer)?, page);
        let me = rig.me(&mut browser).await?;
        let shown = me.map(|me| (me.email.into(), me.display_name.into()));
        let expected: Option<(String, String)> = match new_accounts {
            NewAccounts::Invited => None,
            NewAccounts::Anyone => Some(("cy@example.test".into(), "cy".into())),
        };
        assert_eq!(
            shown, expected,
            "the user name stands in for a name that is none"
        );
        rig.db.close().await?;
    }
    Ok(())
}

/// Asking for a new login proves nothing, because the person can edit the address. Its time does.
#[tokio::test]
async fn proof_is_the_time_of_the_login() -> Result<()> {
    for purpose in [again(), link()] {
        for (ago, claim, page) in [
            (0, None, None),
            (3600, None, Some("not_fresh")),
            (-90, None, Some("provider_refused")),
            (0, Some("auth_time"), Some("provider_refused")),
        ] {
            let mut rig = Rig::new().await?;
            let is_link = purpose == link();
            if !is_link {
                rig.connect(&rig.ana, &rig.who).await?;
            }
            rig.who.logged_in_ago = ago;
            if let Some(claim) = claim {
                rig.provider.misbehave(Misbehaviour::NoClaim(claim));
            }
            let mut browser = Browser::of(&rig.ana);
            let answer = rig.go(&mut browser, purpose.clone(), &rig.who).await?;
            let expected = match (page, is_link) {
                (None, true) => "/connect".to_owned(),
                (None, false) => "/account/security".to_owned(),
                (Some(why), true) => format!("/account/security?sso={why}"),
                (Some(why), false) => format!("/login?sso={why}"),
            };
            assert_eq!(landed(&answer)?, expected, "{purpose} {ago} {claim:?}");
            if page.is_some() {
                assert_eq!(rig.count("SELECT 1::text FROM sso_pending_links").await?, 0);
                assert_eq!(rig.count(SESSIONS).await?, 0);
                assert!(rig.me(&mut browser).await?.is_some(), "still signed in");
            }
            rig.db.close().await?;
        }
    }
    Ok(())
}

/// Only a login that was proven new opens the changes to the ways into the account.
#[tokio::test]
async fn a_silent_sign_in_is_no_proof() -> Result<()> {
    let rig = Rig::new().await?;
    rig.connect(&rig.ana, &rig.who).await?;
    let mut browser = Browser::default();
    for (purpose, status) in [
        (sign_in("/"), StatusCode::FORBIDDEN),
        (again(), StatusCode::NO_CONTENT),
    ] {
        rig.go(&mut browser, purpose, &rig.who).await?;
        let answer = browser.delete(&rig.app, "/api/me/sign-in/oidc").await?;
        assert_eq!(answer.status, status, "{answer:?}");
    }
    rig.db.close().await
}

/// The scopes are in the address too. Without them the provider says nothing about groups.
#[tokio::test]
async fn an_edited_address_takes_a_role_and_never_gives_one() -> Result<()> {
    let mut rig = Rig::new().await?;
    rig.connect(&rig.ana, &rig.who).await?;
    rig.who.groups = vec![GROUP.to_owned()];
    let mut first = Browser::default();
    rig.go(&mut first, sign_in("/"), &rig.who).await?;
    let role = |me: Option<zettel_api::Me>| me.map(|me| me.instance_role);
    assert_eq!(role(rig.me(&mut first).await?), Some(InstanceRole::Admin));

    let mut second = Browser::default();
    let answer = second
        .post(&rig.app, super::rig::START, sign_in("/"))
        .await?;
    let zettel_api::SsoRedirect { url } = answer.json()?;
    let edited = url.replace("openid+profile+email", "openid");
    assert_ne!(edited, url);
    // What a real provider leaves out then, in both places.
    for claim in ["groups", "email", "name"] {
        rig.provider.misbehave(Misbehaviour::NoClaim(claim));
        rig.provider
            .misbehave(Misbehaviour::Userinfo(claim, json!(null)));
    }
    let back = rig.provider.authorize(&edited, &rig.who)?;
    let answer = second.follow(&rig.app, &back).await?;
    assert_eq!(landed(&answer)?, "/");
    for browser in [&mut second, &mut first] {
        assert_eq!(role(rig.me(browser).await?), Some(InstanceRole::User));
    }
    rig.db.close().await
}

#[tokio::test]
async fn a_server_that_nobody_has_claimed_signs_nobody_in() -> Result<()> {
    let rig = Rig::with(|config| {
        if let Some(sso) = &mut config.sso {
            sso.new_accounts = NewAccounts::Anyone;
        }
    })
    .await?;
    rig.db
        .run("UPDATE instance_settings SET claimed_at = NULL", &[])
        .await?;
    let cy = Persona::new("cy");
    let answer = rig.go(&mut Browser::default(), sign_in("/"), &cy).await?;
    assert_eq!(landed(&answer)?, "/login?sso=setup_required");
    assert_eq!(rig.count("SELECT email FROM users").await?, 2);
    rig.db.close().await
}

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Everything a log could be asked for, over the whole way, with failures.
#[tokio::test]
async fn the_log_holds_nothing_that_opens_anything() -> Result<()> {
    let log = Log::default();
    let writer = log.clone();
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::DEBUG)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .init();
    let rig = Rig::new().await?;
    let mut browser = Browser::of(&rig.ana);
    let mut cookies = Vec::new();
    let back = rig.at_provider(&mut browser, link(), &rig.who).await?;
    cookies.extend(browser.cookies.values().cloned());
    let answer = browser.follow(&rig.app, &back).await?;
    assert_eq!(landed(&answer)?, "/connect");
    cookies.extend(browser.cookies.values().cloned());
    let shown = json!({ "provider_email": rig.who.email });
    let yes = browser.post(&rig.app, super::rig::CONNECT, shown).await?;
    assert_eq!(yes.status, StatusCode::NO_CONTENT);
    for rule in [None, Some(Misbehaviour::EchoedRequest)] {
        if let Some(rule) = rule {
            rig.provider.misbehave(rule);
        }
        let mut browser = Browser::default();
        let back = rig
            .at_provider(&mut browser, sign_in("/"), &rig.who)
            .await?;
        cookies.extend(browser.cookies.values().cloned());
        browser.follow(&rig.app, &back).await?;
        cookies.extend(browser.cookies.values().cloned());
    }
    rig.db.close().await?;

    let text = {
        let bytes = log.0.lock().unwrap_or_else(PoisonError::into_inner);
        String::from_utf8_lossy(&bytes).into_owned()
    };
    ensure!(text.contains("somebody came back"), "nothing was logged");
    ensure!(text.contains("a sign-in through the provider failed"));
    let secrets = rig.provider.secrets();
    for secret in secrets.iter().chain(&cookies).chain([&rig.who.subject]) {
        ensure!(!text.contains(secret.as_str()), "{secret} is in the log");
    }
    Ok(())
}
