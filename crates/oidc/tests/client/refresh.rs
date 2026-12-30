//! Asking about somebody again without them.

use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use serde_json::json;
use zettel_oidc::{Client, Error, Groups, Person, RefreshToken, Refreshed, Unrefreshed};
use zettel_oidc_mock::{Endpoint, Misbehaviour, Trouble};

use crate::rig::{Rig, client_asking};

const OFFLINE: &str = "openid profile email offline_access";

struct Asked {
    rig: Rig,
    token: RefreshToken,
}

impl Asked {
    /// Ana has signed in at a server that wants to ask again.
    async fn new() -> Result<Self> {
        let mut rig = Rig::new().await?;
        rig.client = client_asking(&rig.provider, OFFLINE)?;
        rig.who.groups = vec!["cooks".to_owned()];
        rig.provider.welcome(rig.who.clone());
        let sign_in = rig.sign_in().await??;
        let token = sign_in.refresh.context("no refresh token")?;
        Ok(Self { rig, token })
    }

    async fn ask(&self) -> Result<Refreshed, Unrefreshed> {
        let subject = &self.rig.who.subject;
        self.rig.client.refresh(&self.token, subject).await
    }

    /// Asks with each token once, as a provider wants it.
    async fn ask_on(&mut self) -> Result<Person> {
        match self.ask().await? {
            Refreshed::Known { person, next } => {
                self.token = next.context("no other token")?;
                Ok(*person)
            }
            Refreshed::Refused => bail!("refused"),
        }
    }
}

#[tokio::test]
async fn the_provider_says_what_it_knows_now() -> Result<()> {
    let mut asked = Asked::new().await?;
    let person = asked.ask_on().await?;
    assert_eq!(person.subject.as_str(), asked.rig.who.subject);
    assert_eq!(person.profile.groups, Groups::Of(vec!["cooks".to_owned()]));

    let mut changed = asked.rig.who.clone();
    changed.groups = vec!["bakers".to_owned()];
    changed.name = "Ana Baker".to_owned();
    asked.rig.provider.welcome(changed);
    let person = asked.ask_on().await?;
    assert_eq!(person.profile.groups, Groups::Of(vec!["bakers".to_owned()]));
    assert_eq!(person.profile.name.as_deref(), Some("Ana Baker"));

    // What the ID token leaves out is asked for, as after a sign-in.
    asked
        .rig
        .provider
        .misbehave(Misbehaviour::NoClaim("groups"));
    let person = asked.ask_on().await?;
    assert_eq!(person.profile.groups, Groups::Of(vec!["bakers".to_owned()]));
    Ok(())
}

#[tokio::test]
async fn whoever_is_gone_is_refused_like_a_token_that_was_used() -> Result<()> {
    let asked = Asked::new().await?;
    asked.rig.provider.deactivate(&asked.rig.who);
    assert_eq!(asked.ask().await?, Refreshed::Refused);

    let mut asked = Asked::new().await?;
    asked.rig.provider.give_no_grace();
    let first = asked.token.clone();
    asked.ask_on().await?;
    asked.token = first;
    assert_eq!(asked.ask().await?, Refreshed::Refused);

    let asked = Asked::new().await?;
    asked.rig.provider.misbehave(Misbehaviour::RefusesToRefresh);
    assert_eq!(asked.ask().await?, Refreshed::Refused);
    asked.rig.provider.behave();
    assert!(matches!(asked.ask().await?, Refreshed::Known { .. }));
    Ok(())
}

/// A client that did not get the answer may ask once more, for a short time.
#[tokio::test]
async fn a_lost_answer_is_asked_for_again() -> Result<()> {
    let asked = Asked::new().await?;
    assert!(matches!(asked.ask().await?, Refreshed::Known { .. }));
    assert!(matches!(asked.ask().await?, Refreshed::Known { .. }));
    Ok(())
}

#[tokio::test]
async fn trouble_says_nothing_about_the_person_and_what_became_of_the_token() -> Result<()> {
    let asked = Asked::new().await?;
    let provider = &asked.rig.provider;
    let at_token = |trouble| Misbehaviour::At(Endpoint::Token, trouble);
    for (rule, expected) in [
        (at_token(Trouble::Status(503, String::new())), "unanswered"),
        (at_token(Trouble::Status(429, String::new())), "unanswered"),
        (at_token(Trouble::TooLarge), "unanswered"),
        // Something in between answered in its place, and may have thrown the next token away.
        (
            at_token(Trouble::Status(200, "<h1>".to_owned())),
            "unanswered",
        ),
        (at_token(Trouble::Status(200, String::new())), "unanswered"),
        (at_token(Trouble::Status(204, String::new())), "unanswered"),
        (
            at_token(Trouble::Status(400, "<h1>".to_owned())),
            "not asked",
        ),
        (at_token(Trouble::Status(404, String::new())), "not asked"),
        (Misbehaviour::EchoedRequest, "not asked"),
        (Misbehaviour::ForeignKey, "unusable"),
        (
            Misbehaviour::Claim("sub", json!("somebody-else")),
            "unusable",
        ),
        (Misbehaviour::Claim("iat", json!(1)), "unusable"),
        (
            Misbehaviour::TokenAnswer("id_token", json!(null)),
            "unusable",
        ),
    ] {
        provider.misbehave(rule.clone());
        let error = asked.ask().await.err().context("accepted")?;
        asked.rig.check_text(&format!("{error} {error:?}"))?;
        let found = match &error {
            Unrefreshed::NotAsked(_) => "not asked",
            Unrefreshed::Unanswered(_) => "unanswered",
            Unrefreshed::Unusable { next, .. } => {
                assert!(next.is_some(), "{rule:?}: the next token is lost");
                "unusable"
            }
        };
        assert_eq!(found, expected, "{rule:?}: {error}");
        provider.behave();
    }
    Ok(())
}

/// A client that knows the provider still asks whether it is there, so that the token is not used up.
#[tokio::test(start_paused = true)]
async fn a_provider_that_is_away_gets_no_token() -> Result<()> {
    let asked = Asked::new().await?;
    asked.rig.provider.misbehave(Misbehaviour::Down);
    // What it knows is still good, and no longer says that the provider is there.
    tokio::time::advance(Duration::from_secs(10)).await;
    let before = asked.rig.provider.requests().token;
    let error = asked.ask().await.err().context("accepted")?;
    assert!(
        matches!(&error, Unrefreshed::NotAsked(Error::Unavailable(_))),
        "{error}"
    );
    assert_eq!(asked.rig.provider.requests().token, before);
    Ok(())
}

/// It was there a moment ago, so nobody asks whether it is. Now nothing answers where the token goes, and it never left.
#[tokio::test]
async fn a_token_that_found_no_connection_was_not_used() -> Result<()> {
    let mut asked = Asked::new().await?;
    let nobody = std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?;
    let address = json!(format!("http://{nobody}/token"));
    let provider = &asked.rig.provider;
    provider.misbehave(Misbehaviour::Discovery("token_endpoint", address));
    asked.rig.client = client_asking(provider, OFFLINE)?;
    let error = asked.ask().await.err().context("accepted")?;
    assert!(
        matches!(&error, Unrefreshed::NotAsked(Error::Unavailable(_))),
        "{error}"
    );
    Ok(())
}

/// One that was not asked for ends with the session at the provider. Its end would say nothing about the person.
#[tokio::test]
async fn a_token_that_nobody_asked_for_is_not_kept() -> Result<()> {
    let refresh = async |rig: &Rig| anyhow::Ok(rig.sign_in().await??.refresh);
    let mut rig = Rig::new().await?;
    let given = Misbehaviour::TokenAnswer("refresh_token", json!("given-anyway"));
    rig.provider.misbehave(given);
    assert_eq!(refresh(&rig).await?, None);
    rig.provider.behave();

    // Asked for, and the provider does not offer it.
    let offline: Client = client_asking(&rig.provider, OFFLINE)?;
    rig.client = offline;
    assert!(refresh(&rig).await?.is_some());
    for useless in [json!(null), json!(""), json!(7)] {
        rig.provider
            .misbehave(Misbehaviour::TokenAnswer("refresh_token", useless));
        assert_eq!(refresh(&rig).await?, None);
        rig.provider.behave();
    }
    rig.provider.offer_no_refresh_tokens();
    assert_eq!(refresh(&rig).await?, None);
    let given = Misbehaviour::TokenAnswer("refresh_token", json!("given-anyway"));
    rig.provider.misbehave(given);
    assert_eq!(
        refresh(&rig).await?,
        None,
        "it says that it did not grant it"
    );
    Ok(())
}
