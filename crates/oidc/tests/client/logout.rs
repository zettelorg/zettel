use std::time::{Duration, SystemTime};

use anyhow::{Context as _, Result, bail};
use serde_json::{Value, json};
use zettel_oidc::{Error, Logout};
use zettel_oidc_mock::{Ended, Misbehaviour, SignWith};

use crate::rig::Rig;

async fn outcome(rig: &Rig, ended: Ended<'_>, rule: Misbehaviour) -> Result<Result<Logout, Error>> {
    rig.provider.behave();
    rig.provider.misbehave(rule);
    let token = rig.provider.logout_token(ended)?;
    rig.provider.behave();
    let outcome = rig.client.logout(&token).await;
    if let Err(error) = &outcome {
        rig.check_text(&format!("{error} {error:?}"))?;
    }
    Ok(outcome)
}

#[tokio::test]
async fn a_logout_token_says_who_which_session_and_when() -> Result<()> {
    let rig = Rig::new().await?;
    let before = SystemTime::now() - Duration::from_secs(1);
    for kind in [SignWith::Ed25519, SignWith::P256] {
        rig.provider.sign_with(kind);
        let token = rig.provider.logout_token(Ended::SessionOf(&rig.who))?;
        let logout = rig.client.logout(&token).await?;
        let zettel_oidc::Ended::SessionOf { subject, session } = logout.ended else {
            bail!("something is missing");
        };
        assert_eq!(subject.as_str(), rig.who.subject);
        assert_eq!(session.as_str(), rig.who.session);
        assert!(logout.issued_at >= before && logout.issued_at <= SystemTime::now());
    }
    let token = rig.provider.logout_token(Ended::Session(&rig.who))?;
    let ended = rig.client.logout(&token).await?.ended;
    assert!(matches!(ended, zettel_oidc::Ended::Session(_)));
    let token = rig.provider.logout_token(Ended::AllOf(&rig.who))?;
    let ended = rig.client.logout(&token).await?.ended;
    assert!(matches!(ended, zettel_oidc::Ended::AllOf(_)));
    Ok(())
}

#[tokio::test]
async fn a_logout_token_that_breaks_a_rule_ends_nothing() -> Result<()> {
    let rig = Rig::new().await?;
    let claim = |name, value| Misbehaviour::Claim(name, value);
    for rule in [
        claim("iss", json!("https://evil.test/")),
        claim("aud", json!("other")),
        claim("exp", json!(1)),
        claim("iat", json!(i64::MAX)),
        claim("sid", json!("x".repeat(256))),
        claim("sid", json!("")),
        claim("nonce", json!("n")),
        claim("events", json!({})),
        Misbehaviour::NoClaim("events"),
        Misbehaviour::NoClaim("iat"),
        Misbehaviour::NoClaim("exp"),
        Misbehaviour::NoneAlgorithm,
        Misbehaviour::SignedWithPublicKey,
        Misbehaviour::SignedWithClientSecret,
        Misbehaviour::ForeignKey,
        Misbehaviour::ChangedPayload,
        Misbehaviour::Header("typ", json!("at+jwt")),
    ] {
        let outcome = outcome(&rig, Ended::SessionOf(&rig.who), rule.clone()).await?;
        assert!(
            matches!(outcome, Err(Error::Invalid(_))),
            "{rule:?}: {outcome:?}"
        );
    }
    let nobody = Misbehaviour::NoClaim("sub");
    let nobody = outcome(&rig, Ended::AllOf(&rig.who), nobody).await?;
    assert!(matches!(nobody, Err(Error::Invalid(_))));
    // A token of an hour ago is late, but it still says something true.
    let late = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?;
    let late = claim("iat", json!(late.as_secs() - 3500));
    outcome(&rig, Ended::SessionOf(&rig.who), late).await??;
    Ok(())
}

#[tokio::test]
async fn id_tokens_and_logout_tokens_do_not_pass_for_each_other() -> Result<()> {
    let rig = Rig::new().await?;
    let event = json!({"http://schemas.openid.net/event/backchannel-logout": {}});

    // Whatever the header says, a sign-in needs its nonce …
    let logout = rig.provider.logout_token(Ended::SessionOf(&rig.who))?;
    let error = rig
        .refusal(&[Misbehaviour::TokenAnswer("id_token", json!(logout))])
        .await?;
    assert!(error.to_string().contains("not an ID token"), "{error}");
    rig.provider
        .misbehave(Misbehaviour::Header("typ", json!(null)));
    let logout = rig.provider.logout_token(Ended::SessionOf(&rig.who))?;
    let error = rig
        .refusal(&[Misbehaviour::TokenAnswer("id_token", json!(logout))])
        .await?;
    assert!(error.to_string().contains("nonce"), "{error}");

    // … and a logout needs its event, and must not have a nonce.
    rig.provider
        .misbehave(Misbehaviour::Claim("events", Value::Null));
    rig.sign_in().await??;
    let is_id_token = |text: &String| text.split('.').count() == 3 && text.starts_with("ey");
    let secrets = rig.provider.secrets();
    let id_token = secrets.iter().rev().find(|&text| is_id_token(text));
    let error = rig
        .client
        .logout(id_token.context("no ID token")?)
        .await
        .err();
    assert!(matches!(error, Some(Error::Invalid(_))), "{error:?}");

    rig.provider.behave();
    rig.provider.misbehave(Misbehaviour::Claim("events", event));
    rig.sign_in().await??;
    let secrets = rig.provider.secrets();
    let id_token = secrets.iter().rev().find(|&text| is_id_token(text));
    let error = rig
        .client
        .logout(id_token.context("no ID token")?)
        .await
        .err();
    let text = error.context("accepted")?.to_string();
    assert!(text.contains("nonce"), "{text}");
    Ok(())
}

#[tokio::test]
async fn an_unreachable_provider_is_told_to_try_again() -> Result<()> {
    let rig = Rig::new().await?;
    let token = rig.provider.logout_token(Ended::SessionOf(&rig.who))?;
    rig.provider.misbehave(Misbehaviour::Down);
    let error = rig.client.logout(&token).await.err();
    assert!(matches!(error, Some(Error::Unavailable(_))), "{error:?}");
    Ok(())
}
