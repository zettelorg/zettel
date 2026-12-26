//! Everything a provider, or somebody who pretends to be one, may send that must not count.

use anyhow::Result;
use serde_json::{Value, json};
use zettel_oidc::Error;
use zettel_oidc_mock::{Endpoint, Misbehaviour, SignWith, Trouble};

use crate::rig::Rig;

fn now() -> Result<i64> {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?;
    Ok(i64::try_from(since.as_secs())?)
}

async fn check_all(rig: &Rig, cases: Vec<(Misbehaviour, &str)>) -> Result<()> {
    for (rule, reason) in cases {
        let error = rig.refusal(std::slice::from_ref(&rule)).await?;
        assert!(matches!(error, Error::Invalid(_)), "{rule:?}: {error}");
        assert!(error.to_string().contains(reason), "{rule:?}: {error}");
    }
    // The provider was all right the whole time.
    rig.sign_in().await??;
    Ok(())
}

#[tokio::test]
async fn an_id_token_with_a_wrong_claim() -> Result<()> {
    let rig = Rig::new().await?;
    let now = now()?;
    let wrong = |name, value| Misbehaviour::Claim(name, value);
    let without_slash = rig.provider.issuer().trim_end_matches('/').to_owned();
    check_all(
        &rig,
        vec![
            (wrong("iss", json!("https://evil.test/")), "issuer"),
            (wrong("iss", json!(without_slash)), "issuer"),
            (wrong("aud", json!("other")), "audience"),
            (wrong("aud", json!(["zettel-test", "other"])), "audience"),
            (wrong("aud", json!([])), "audience"),
            (wrong("azp", json!("other")), "authorized party"),
            (wrong("exp", json!(now - 70)), "expiry"),
            (wrong("iat", json!(now + 120)), "issue time"),
            (wrong("iat", json!(now - 660)), "too old"),
            (wrong("nbf", json!(now + 120)), "start time"),
            (Misbehaviour::WrongNonce, "another sign-in"),
            (wrong("sub", json!("a b")), "sub"),
            (wrong("sub", json!("x".repeat(256))), "sub"),
            (wrong("sid", json!("x".repeat(256))), "sid"),
        ],
    )
    .await
}

#[tokio::test]
async fn an_id_token_with_a_missing_or_malformed_claim() -> Result<()> {
    let rig = Rig::new().await?;
    let mut cases = Vec::new();
    for name in ["iss", "aud", "exp", "iat", "nonce", "sub"] {
        cases.push((Misbehaviour::NoClaim(name), name));
        cases.push((Misbehaviour::Claim(name, Value::Null), name));
        cases.push((Misbehaviour::Claim(name, json!({"x": 1})), name));
    }
    check_all(&rig, cases).await
}

#[tokio::test]
async fn a_token_the_provider_did_not_sign_as_it_should() -> Result<()> {
    let rig = Rig::new().await?;
    for kind in [SignWith::Ed25519, SignWith::P256] {
        rig.provider.sign_with(kind);
        check_all(
            &rig,
            vec![
                (Misbehaviour::NoneAlgorithm, "RS256, ES256 or EdDSA"),
                (Misbehaviour::Header("alg", json!("None")), "RS256"),
                (Misbehaviour::Header("alg", json!("RS512")), "RS256"),
                (Misbehaviour::SignedWithClientSecret, "choose a signing key"),
                (Misbehaviour::SignedWithPublicKey, "choose a signing key"),
                (Misbehaviour::ForeignKey, "wrong signature"),
                (Misbehaviour::ChangedPayload, "wrong signature"),
                (Misbehaviour::Header("crit", json!(["b64"])), "critical"),
                (Misbehaviour::Header("alg", Value::Null), "alg"),
                (
                    Misbehaviour::Header("typ", json!("at+jwt")),
                    "not an ID token",
                ),
                (
                    Misbehaviour::Header("typ", json!("logout+jwt")),
                    "not an ID token",
                ),
                (Misbehaviour::Encrypted, "encrypted"),
            ],
        )
        .await?;
    }
    Ok(())
}

#[tokio::test]
async fn a_key_the_token_brings_along() -> Result<()> {
    let rig = Rig::new().await?;
    let document = format!("{}.well-known/openid-configuration", rig.provider.issuer());
    let jwk = json!({"kty": "OKP", "crv": "Ed25519", "x": "A".repeat(43)});
    for header in [
        Misbehaviour::Header("jku", json!(document)),
        Misbehaviour::Header("x5u", json!(document)),
        Misbehaviour::Header("jwk", jwk),
    ] {
        let before = rig.provider.requests().discovery;
        rig.refusal(&[header.clone(), Misbehaviour::ForeignKey])
            .await?;
        assert!(
            rig.provider.requests().discovery <= before + 1,
            "{header:?}"
        );
        // They are not an error. They are not read.
        rig.provider.misbehave(header);
        rig.sign_in().await??;
    }
    Ok(())
}

#[tokio::test]
async fn a_token_answer_that_is_not_one() -> Result<()> {
    let rig = Rig::new().await?;
    let answers = |status, body: &str| {
        Misbehaviour::At(Endpoint::Token, Trouble::Status(status, body.to_owned()))
    };
    let answer = |name, value| Misbehaviour::TokenAnswer(name, value);
    check_all(
        &rig,
        vec![
            (answers(200, "<html>"), "token answer"),
            (answers(200, "{}"), "id_token"),
            (answer("id_token", json!("")), "three parts"),
            (answer("id_token", json!("a.b")), "three parts"),
            (answer("id_token", json!("a.b.c.d")), "three parts"),
            (answer("id_token", json!("x".repeat(70_000))), "too long"),
            (answer("scope", json!(1)), "scope"),
        ],
    )
    .await
}

#[tokio::test]
async fn userinfo_that_is_not_about_this_person() -> Result<()> {
    let rig = Rig::new().await?;
    let missing = || Misbehaviour::NoClaim("email");
    let answers = |status, body: &str| {
        Misbehaviour::At(Endpoint::Userinfo, Trouble::Status(status, body.to_owned()))
    };
    for (rule, reason) in [
        (
            Misbehaviour::Userinfo("sub", json!("other")),
            "somebody else",
        ),
        (Misbehaviour::Userinfo("sub", Value::Null), "sub"),
        (
            answers(200, r#""ana@example.test""#),
            "userinfo is malformed",
        ),
        (answers(401, ""), "401"),
        (
            Misbehaviour::TokenAnswer("token_type", json!("DPoP")),
            "bearer",
        ),
    ] {
        let error = rig.refusal(&[missing(), rule.clone()]).await?;
        assert!(error.to_string().contains(reason), "{rule:?}: {error}");
    }
    Ok(())
}

#[tokio::test]
async fn a_discovery_document_that_breaks_a_rule() -> Result<()> {
    let mut rig = Rig::new().await?;
    for (name, value) in [
        ("issuer", json!("https://evil.test/")),
        ("issuer", Value::Null),
        ("token_endpoint", json!("http://192.0.2.1/token")),
        ("jwks_uri", json!("file:///etc/passwd")),
        ("jwks_uri", json!("http://169.254.169.254/x")),
        ("userinfo_endpoint", json!("http://auth.example.test/")),
        ("authorization_endpoint", json!("javascript:alert(1)")),
        (
            "token_endpoint_auth_methods_supported",
            json!(["private_key_jwt"]),
        ),
        ("code_challenge_methods_supported", json!(["plain"])),
    ] {
        rig.forget()?;
        let error = rig
            .refusal(&[Misbehaviour::Discovery(name, value.clone())])
            .await?;
        assert!(
            matches!(error, Error::Invalid(_)),
            "{name}={value}: {error}"
        );
        assert_eq!(rig.provider.requests().token, 0);
    }
    Ok(())
}

#[tokio::test]
async fn a_provider_without_a_signing_key() -> Result<()> {
    let rig = Rig::new().await?;
    let rules = [
        Misbehaviour::KeySet(json!({})),
        Misbehaviour::SignedWithClientSecret,
    ];
    let error = rig.refusal(&rules).await?;
    assert!(
        error.to_string().contains("choose a signing key"),
        "{error}"
    );
    Ok(())
}

#[tokio::test]
async fn a_callback_from_another_provider() -> Result<()> {
    let mut rig = Rig::new().await?;
    let evil = Misbehaviour::CallbackIssuer("https://evil.test/".to_owned());
    let error = rig.refusal(&[evil]).await?;
    assert!(error.to_string().contains("another provider"), "{error}");

    let promise = Misbehaviour::Discovery(
        "authorization_response_iss_parameter_supported",
        json!(true),
    );
    rig.forget()?;
    let error = rig.refusal(std::slice::from_ref(&promise)).await?;
    assert!(error.to_string().contains("does not name"), "{error}");
    assert_eq!(rig.provider.requests().token, 0, "the code was not sent");

    rig.provider.misbehave(promise);
    let right = Misbehaviour::CallbackIssuer(rig.provider.issuer().to_owned());
    rig.provider.misbehave(right);
    rig.sign_in().await??;
    Ok(())
}
