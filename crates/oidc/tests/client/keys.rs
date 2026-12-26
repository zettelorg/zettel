//! When the provider's keys are read, and when not. The clock is moved by hand.

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use serde_json::json;
use tokio::task::JoinSet;
use tokio::time::{advance, timeout};
use zettel_oidc::Error;
use zettel_oidc_mock::{Ended, Endpoint, KeyName, Misbehaviour, SignWith, Trouble};

use crate::rig::Rig;

const PAUSE: Duration = Duration::from_secs(10);

#[tokio::test(start_paused = true)]
async fn keys_are_kept_for_an_hour() -> Result<()> {
    let rig = Rig::new().await?;
    for _ in 0..3 {
        rig.sign_in().await??;
    }
    assert_eq!(rig.provider.requests().keys, 1);
    advance(Duration::from_secs(3601)).await;
    rig.sign_in().await??;
    assert_eq!(rig.provider.requests().keys, 2);
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn new_keys_are_found_whatever_they_are_called() -> Result<()> {
    let rig = Rig::new().await?;
    rig.sign_in().await??;
    for (name, reads) in [(KeyName::New, 2), (KeyName::Same, 3)] {
        advance(PAUSE).await;
        rig.provider.replace_keys(name)?;
        rig.sign_in().await??;
        assert_eq!(rig.provider.requests().keys, reads, "{name:?}");
    }
    advance(PAUSE).await;
    rig.provider.sign_with(SignWith::Rsa);
    rig.provider.replace_keys(KeyName::New)?;
    rig.sign_in().await??;
    assert_eq!(rig.provider.requests().keys, 4, "RS256");
    rig.provider.sign_with(SignWith::Ed25519);
    // Without any name, the one key of that type has to do.
    advance(PAUSE).await;
    rig.provider.replace_keys(KeyName::New)?;
    rig.provider
        .misbehave(Misbehaviour::Header("kid", json!(null)));
    rig.sign_in().await??;
    assert_eq!(rig.provider.requests().keys, 5);
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn an_old_key_is_worth_nothing_once_new_ones_were_read() -> Result<()> {
    let rig = Rig::new().await?;
    let old = rig.provider.logout_token(Ended::SessionOf(&rig.who))?;
    rig.client.logout(&old).await?;
    advance(PAUSE).await;
    rig.provider.replace_keys(KeyName::New)?;
    rig.sign_in().await??;
    advance(PAUSE).await;
    assert!(matches!(
        rig.client.logout(&old).await,
        Err(Error::Invalid(_))
    ));
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn unknown_keys_cause_one_request_in_ten_seconds() -> Result<()> {
    let rig = Rig::new().await?;
    rig.sign_in().await??;
    let unknown = Misbehaviour::Header("kid", json!("unknown"));
    // The keys were read a moment ago. Nobody can say yet that the key does not exist.
    advance(Duration::from_secs(1)).await;
    let error = rig.refusal(std::slice::from_ref(&unknown)).await?;
    assert!(matches!(error, Error::Unavailable(_)), "{error}");
    assert_eq!(rig.provider.requests().keys, 1);

    advance(PAUSE).await;
    let error = rig.refusal(std::slice::from_ref(&unknown)).await?;
    assert!(matches!(error, Error::Invalid(_)), "{error}");
    for _ in 0..20 {
        rig.refusal(std::slice::from_ref(&unknown)).await?;
        rig.refusal(&[Misbehaviour::ForeignKey]).await?;
    }
    assert_eq!(rig.provider.requests().keys, 2);
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn a_hundred_sign_ins_share_one_request_for_new_keys() -> Result<()> {
    let rig = Arc::new(Rig::new().await?);
    rig.sign_in().await??;
    advance(PAUSE).await;
    rig.provider.replace_keys(KeyName::New)?;
    let mut all = JoinSet::new();
    for _ in 0..100 {
        let rig = Arc::clone(&rig);
        all.spawn(async move { rig.sign_in().await });
    }
    for outcome in all.join_all().await {
        outcome??;
    }
    assert_eq!(rig.provider.requests().keys, 2);
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn forged_tokens_during_an_interruption_do_not_keep_people_out() -> Result<()> {
    let rig = Rig::new().await?;
    rig.sign_in().await??;
    rig.provider
        .misbehave(Misbehaviour::Header("kid", json!("unknown")));
    let forged = rig.provider.logout_token(Ended::SessionOf(&rig.who))?;
    rig.provider.behave();
    advance(PAUSE).await;
    for trouble in [Trouble::Status(502, String::new()), Trouble::Hangs] {
        rig.provider
            .misbehave(Misbehaviour::At(Endpoint::Keys, trouble));
        let error = rig.client.logout(&forged).await.err();
        assert!(matches!(error, Some(Error::Unavailable(_))), "{error:?}");
        // The keys are still unreachable, and the ones from before are good.
        rig.sign_in().await??;
        rig.provider.behave();
        advance(PAUSE).await;
    }
    Ok(())
}

/// A proxy answers for a provider that restarts, and it knows no such page.
#[tokio::test(start_paused = true)]
async fn a_proxy_in_place_of_the_provider_loses_neither_keys_nor_logouts() -> Result<()> {
    let rig = Rig::new().await?;
    rig.sign_in().await??;
    for name in [KeyName::New, KeyName::Same] {
        for endpoint in [Endpoint::Discovery, Endpoint::Keys] {
            for trouble in [
                Trouble::Status(404, "404 page not found".to_owned()),
                Trouble::Status(403, String::new()),
                Trouble::Status(204, String::new()),
                Trouble::Status(404, "x".repeat(300_000)),
                Trouble::Redirect,
            ] {
                let known = rig.provider.logout_token(Ended::SessionOf(&rig.who))?;
                advance(PAUSE).await;
                rig.provider.replace_keys(name)?;
                let new = rig.provider.logout_token(Ended::SessionOf(&rig.who))?;
                rig.provider.misbehave(Misbehaviour::At(endpoint, trouble));
                let error = rig.client.logout(&new).await.err();
                assert!(matches!(error, Some(Error::Unavailable(_))), "{error:?}");
                rig.client.logout(&known).await?;
                rig.provider.behave();
                advance(PAUSE).await;
                rig.client.logout(&new).await?;
            }
        }
    }
    Ok(())
}

/// With status 200, in place of a document: a page for people, or something else that is no use.
#[tokio::test(start_paused = true)]
async fn an_unusable_document_leaves_the_last_good_keys_in_use() -> Result<()> {
    let rig = Rig::new().await?;
    rig.sign_in().await??;
    let page = || Trouble::Status(200, "<h1>Back soon</h1>".to_owned());
    for rule in [
        Misbehaviour::At(Endpoint::Discovery, page()),
        Misbehaviour::At(Endpoint::Keys, page()),
        Misbehaviour::At(Endpoint::Discovery, Trouble::TooLarge),
        Misbehaviour::At(Endpoint::Keys, Trouble::TooLarge),
        Misbehaviour::Discovery("issuer", json!("https://evil.test/")),
        Misbehaviour::Discovery("jwks_uri", json!("http://192.0.2.1/")),
        Misbehaviour::KeySet(json!({})),
        Misbehaviour::KeySet(json!({"keys": []})),
        Misbehaviour::KeySet(json!({"keys": [{"kid": "x", "kty": "AKP"}]})),
    ] {
        advance(PAUSE).await;
        rig.provider.misbehave(rule.clone());
        let error = rig.client.check().await.err();
        assert!(
            matches!(error, Some(Error::Unavailable(_))),
            "{rule:?}: {error:?}"
        );
        rig.sign_in().await??;
        let token = rig.provider.logout_token(Ended::SessionOf(&rig.who))?;
        rig.client.logout(&token).await?;
        rig.provider.behave();
    }
    Ok(())
}

/// The browser would show an error page of the provider's proxy, and nobody would know the way back.
#[tokio::test(start_paused = true)]
async fn nobody_is_sent_to_a_provider_that_is_away() -> Result<()> {
    let rig = Rig::new().await?;
    rig.sign_in().await??;
    advance(PAUSE).await;
    let away = Trouble::Status(502, "Bad Gateway".to_owned());
    rig.provider
        .misbehave(Misbehaviour::At(Endpoint::Discovery, away));
    let before = rig.provider.requests().discovery;
    for _ in 0..5 {
        let error = rig.sign_in().await?.err();
        assert!(matches!(error, Some(Error::Unavailable(_))), "{error:?}");
    }
    let asked = rig.provider.requests().discovery - before;
    assert_eq!(asked, 1, "however often somebody tries");
    // What it says is still understood.
    let token = rig.provider.logout_token(Ended::SessionOf(&rig.who))?;
    rig.client.logout(&token).await?;

    rig.provider.behave();
    advance(PAUSE).await;
    rig.sign_in().await??;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn a_withdrawn_key_is_refused_after_an_hour_at_the_latest() -> Result<()> {
    let rig = Rig::new().await?;
    let old = rig.provider.logout_token(Ended::SessionOf(&rig.who))?;
    rig.client.logout(&old).await?;
    rig.provider.replace_keys(KeyName::New)?;
    advance(Duration::from_secs(3590)).await;
    rig.client.logout(&old).await?;
    advance(Duration::from_secs(10)).await;
    let error = rig.client.logout(&old).await.err();
    assert!(matches!(error, Some(Error::Invalid(_))), "{error:?}");

    // Not even a provider that cannot be read makes it longer.
    let last = rig.provider.logout_token(Ended::SessionOf(&rig.who))?;
    rig.client.logout(&last).await?;
    rig.provider.misbehave(Misbehaviour::KeySet(json!({})));
    advance(Duration::from_secs(3600)).await;
    let error = rig.client.logout(&last).await.err();
    assert!(matches!(error, Some(Error::Unavailable(_))), "{error:?}");
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn a_logout_is_only_refused_for_what_its_token_says() -> Result<()> {
    let mut rig = Rig::new().await?;
    let good = rig.provider.logout_token(Ended::SessionOf(&rig.who))?;
    for rule in [
        Misbehaviour::KeySet(json!({})),
        Misbehaviour::Discovery("issuer", json!("https://evil.test/")),
        Misbehaviour::At(Endpoint::Keys, Trouble::Status(200, "<html>".to_owned())),
        Misbehaviour::At(Endpoint::Discovery, Trouble::TooLarge),
    ] {
        rig.forget()?;
        rig.provider.misbehave(rule.clone());
        let error = rig.client.logout(&good).await.err();
        assert!(
            matches!(error, Some(Error::Unavailable(_))),
            "{rule:?}: {error:?}"
        );
        let error = rig.client.logout("not a token").await.err();
        assert!(matches!(error, Some(Error::Invalid(_))), "{error:?}");
        rig.provider.behave();
    }
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn hanging_up_does_not_cause_more_requests() -> Result<()> {
    let rig = Rig::new().await?;
    rig.sign_in().await??;
    let slow = Misbehaviour::At(Endpoint::Keys, Trouble::Late(5));
    rig.provider.misbehave(slow);
    rig.provider
        .misbehave(Misbehaviour::Header("kid", json!("unknown")));
    let forged = rig.provider.logout_token(Ended::SessionOf(&rig.who))?;
    advance(PAUSE).await;
    for _ in 0..20 {
        let _ = timeout(Duration::from_millis(100), rig.client.logout(&forged)).await;
    }
    assert_eq!(rig.provider.requests().keys, 2);
    Ok(())
}
