use std::time::{Duration, SystemTime};

use anyhow::{Context as _, Result};
use serde_json::json;
use zettel_oidc::{AnyLogin, AttemptSecret, EmailStatus, Error, GrantedScopes, Groups, MaxAge};
use zettel_oidc_mock::{Misbehaviour, SignWith};

use crate::rig::{Callback, FRESH, Rig, any, client};

#[tokio::test]
async fn somebody_signs_in() -> Result<()> {
    let mut rig = Rig::new().await?;
    rig.who.groups = vec!["staff".to_owned(), " staff".to_owned()];
    for kind in [SignWith::Ed25519, SignWith::P256] {
        rig.provider.sign_with(kind);
        let sign_in = rig.sign_in().await??;
        let person = sign_in.person;
        assert_eq!(person.subject.as_str(), rig.who.subject);
        let session = person.session.context("no session")?;
        assert_eq!(session.as_str(), rig.who.session);
        let email = person.profile.email.context("no email")?;
        assert_eq!(email.address, "ana@example.test");
        assert_eq!(email.status, EmailStatus::Unverified);
        assert_eq!(person.profile.username.as_deref(), Some("ana"));
        assert_eq!(person.profile.groups, Groups::Of(rig.who.groups.clone()));
    }
    let asked = rig.provider.requests();
    assert_eq!((asked.discovery, asked.keys, asked.token), (1, 1, 2));
    assert_eq!(asked.userinfo, 0, "the ID token said everything");
    Ok(())
}

#[tokio::test]
async fn the_address_asks_for_what_was_configured() -> Result<()> {
    let rig = Rig::new().await?;
    let attempt = AttemptSecret::random().context("no randomness")?;
    let any = rig.client.authorization(&attempt, AnyLogin).await?;
    let fresh = rig.client.authorization(&attempt, FRESH).await?;
    let field = |url: &url::Url, name: &str| {
        let mut pairs = url.query_pairs();
        pairs
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.to_string())
    };
    assert_eq!(field(&any.url, "response_type").as_deref(), Some("code"));
    assert_eq!(
        field(&any.url, "code_challenge_method").as_deref(),
        Some("S256")
    );
    assert_eq!(
        field(&any.url, "scope").as_deref(),
        Some("openid profile email")
    );
    assert_eq!(field(&any.url, "state"), Some(any.state.clone()));
    assert_eq!(field(&any.url, "max_age"), None);
    assert_eq!(field(&fresh.url, "max_age").as_deref(), Some("30"));
    assert_ne!(any.state, fresh.state);
    let cookie = attempt.to_cookie();
    assert!(!any.url.as_str().contains(&cookie), "the secret stays here");
    Ok(())
}

#[tokio::test]
async fn a_query_in_the_authorization_endpoint_is_kept() -> Result<()> {
    let rig = Rig::new().await?;
    let endpoint = format!("{}authorize/?tenant=1", rig.provider.issuer());
    rig.provider.misbehave(Misbehaviour::Discovery(
        "authorization_endpoint",
        json!(endpoint),
    ));
    let attempt = AttemptSecret::random().context("no randomness")?;
    let url = rig.client.authorization(&attempt, AnyLogin).await?.url;
    assert!(
        url.as_str().contains("?tenant=1&response_type=code&"),
        "{url}"
    );
    Ok(())
}

#[tokio::test]
async fn a_code_works_once_and_only_for_its_own_attempt() -> Result<()> {
    let rig = Rig::new().await?;
    let (mine, other) = (
        AttemptSecret::random().context("no randomness")?,
        AttemptSecret::random().context("no randomness")?,
    );
    let start = rig.client.authorization(&mine, AnyLogin).await?;
    let back = Callback::read(&rig.provider.authorize(start.url.as_str(), &rig.who)?)?;
    assert!(other.answer(&back.state).is_none(), "another browser");

    // Somebody puts a stolen code into a sign-in of their own: the PKCE verifier does not fit.
    let theirs = rig.client.authorization(&other, AnyLogin).await?;
    let returned = any(&other, &theirs.state)?;
    let stolen = rig.client.redeem(returned, &back.code, None).await;
    assert!(matches!(&stolen, Err(Error::Refused(why)) if why.contains("invalid_grant")));

    let start = rig.client.authorization(&mine, AnyLogin).await?;
    let back = Callback::read(&rig.provider.authorize(start.url.as_str(), &rig.who)?)?;
    rig.client
        .redeem(any(&mine, &back.state)?, &back.code, None)
        .await?;
    let again = rig
        .client
        .redeem(any(&mine, &back.state)?, &back.code, None)
        .await;
    assert!(matches!(again, Err(Error::Refused(_))));
    Ok(())
}

#[tokio::test]
async fn a_fresh_login_is_proven_by_its_time() -> Result<()> {
    let mut rig = Rig::new().await?;
    let began = SystemTime::now();
    assert!(
        rig.sign_in_again()
            .await??
            .is_fresh(began, MaxAge::THIRTY_SECONDS)
    );

    // The browser took `max_age` out of the address, and the provider remembered an old login.
    for (ago, fresh) in [(80, true), (100, false), (3600, false)] {
        rig.who.logged_in_ago = ago;
        let sign_in = rig.sign_in_again().await??;
        assert_eq!(
            sign_in.is_fresh(began, MaxAge::THIRTY_SECONDS),
            fresh,
            "{ago} s ago"
        );
        assert!(sign_in.logged_in_at < began);
    }
    let sign_in = rig.sign_in_again().await??;
    assert!(!sign_in.is_fresh(
        SystemTime::now() + Duration::from_secs(60),
        MaxAge::THIRTY_SECONDS
    ));

    rig.provider.misbehave(Misbehaviour::NoClaim("auth_time"));
    let error = rig.sign_in_again().await?.err().context("accepted")?;
    assert!(error.to_string().contains("auth_time"), "{error}");
    rig.sign_in().await??;
    Ok(())
}

#[tokio::test]
async fn the_granted_scopes_are_the_ones_that_reached_the_provider() -> Result<()> {
    let rig = Rig::new().await?;
    let stated = |all: &[&str]| GrantedScopes::Stated(all.iter().map(|&s| s.to_owned()).collect());
    let scopes = rig.sign_in().await??.scopes;
    assert_eq!(scopes, stated(&["openid", "profile", "email"]));

    // Somebody edits the address on its way through their browser.
    let attempt = AttemptSecret::random().context("no randomness")?;
    let start = rig.client.authorization(&attempt, AnyLogin).await?;
    let edited = start.url.as_str().replace("openid+profile+email", "openid");
    let back = Callback::read(&rig.provider.authorize(&edited, &rig.who)?)?;
    let returned = any(&attempt, &back.state)?;
    let sign_in = rig.client.redeem(returned, &back.code, None).await?;
    assert_eq!(sign_in.scopes, stated(&["openid"]));

    rig.provider
        .misbehave(Misbehaviour::TokenAnswer("scope", json!(null)));
    assert_eq!(rig.sign_in().await??.scopes, GrantedScopes::NotStated);
    Ok(())
}

#[tokio::test]
async fn userinfo_is_asked_only_for_what_is_missing() -> Result<()> {
    let mut rig = Rig::new().await?;
    rig.who.groups = vec!["staff".to_owned()];
    for missing in ["email", "groups"] {
        rig.provider.behave();
        rig.provider.misbehave(Misbehaviour::NoClaim(missing));
        let profile = rig.sign_in().await??.person.profile;
        assert_eq!(profile.groups, Groups::Of(vec!["staff".to_owned()]));
        assert!(profile.email.is_some());
    }
    assert_eq!(rig.provider.requests().userinfo, 2);

    let endpoint = Misbehaviour::Discovery("userinfo_endpoint", json!(null));
    rig.provider.misbehave(endpoint);
    rig.forget()?;
    let profile = rig.sign_in().await??.person.profile;
    assert_eq!(profile.groups, Groups::Missing);
    Ok(())
}

#[tokio::test]
async fn malformed_groups_are_reported_as_such() -> Result<()> {
    let rig = Rig::new().await?;
    for claim in [json!("staff"), json!(["staff", 1]), json!({"staff": true})] {
        rig.provider.behave();
        rig.provider.misbehave(Misbehaviour::Claim("groups", claim));
        assert_eq!(
            rig.sign_in().await??.person.profile.groups,
            Groups::Malformed
        );
    }
    Ok(())
}

#[tokio::test]
async fn a_configured_audience_may_stand_next_to_ours() -> Result<()> {
    let mut rig = Rig::new().await?;
    let both = json!([zettel_oidc_mock::CLIENT_ID, "api"]);
    let rules = [
        Misbehaviour::Claim("aud", both),
        Misbehaviour::Claim("azp", json!(zettel_oidc_mock::CLIENT_ID)),
    ];
    let error = rig.refusal(&rules).await?;
    assert!(error.to_string().contains("audience"), "{error}");
    rig.client = client(&rig.provider, &["api"])?;
    for rule in rules {
        rig.provider.misbehave(rule);
    }
    rig.sign_in().await??;
    Ok(())
}

#[tokio::test]
async fn the_secret_can_travel_in_the_body() -> Result<()> {
    let rig = Rig::new().await?;
    let methods = json!(["client_secret_post"]);
    rig.provider.misbehave(Misbehaviour::Discovery(
        "token_endpoint_auth_methods_supported",
        methods,
    ));
    rig.sign_in().await??;
    Ok(())
}

#[tokio::test]
async fn signing_out_at_the_provider_never_waits_for_it() -> Result<()> {
    let rig = Rig::new().await?;
    assert_eq!(rig.client.sign_out_url(), None, "nothing is known yet");
    rig.client.check().await?;
    let url = rig.client.sign_out_url().context("no address")?;
    let expected = format!(
        "{}end-session/?client_id=zettel-test",
        rig.provider.issuer()
    );
    assert_eq!(url.as_str(), expected);
    rig.provider.misbehave(Misbehaviour::Down);
    assert!(rig.client.check().await.is_err());
    assert!(rig.client.sign_out_url().is_some(), "it is remembered");
    Ok(())
}
