//! What must not be in a log. Every refused sign-in in the other files is searched too, by
//! `Rig::refusal`.

use std::io::Write;
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Context as _, Result, ensure};
use serde_json::json;
use zettel_oidc::{AnyLogin, AttemptSecret, Error};
use zettel_oidc_mock::{Ended, Endpoint, Misbehaviour, Trouble};

use crate::rig::{Callback, Rig, any, client_asking};

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Log {
    fn text(&self) -> String {
        let bytes = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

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

#[tokio::test]
async fn a_provider_that_repeats_the_request_reveals_nothing() -> Result<()> {
    let rig = Rig::new().await?;
    let error = rig.refusal(&[Misbehaviour::EchoedRequest]).await?;
    assert!(matches!(&error, Error::Refused(_)), "{error}");
    Ok(())
}

#[tokio::test]
async fn debug_output_of_a_whole_sign_in_reveals_nothing() -> Result<()> {
    let rig = Rig::new().await?;
    let attempt = AttemptSecret::random().context("no randomness")?;
    let start = rig.client.authorization(&attempt, AnyLogin).await?;
    let back = rig.provider.authorize(start.url.as_str(), &rig.who)?;
    let back = Callback::read(&back)?;
    let returned = any(&attempt, &back.state)?;
    let mut shown = format!("{:?} {attempt:?} {start:?} {returned:?}", rig.client);
    let sign_in = rig.client.redeem(returned, &back.code, None).await?;
    shown += &format!("{sign_in:?} {:?} {:?}", sign_in.person, rig.client);
    let token = rig.provider.logout_token(Ended::SessionOf(&rig.who))?;
    shown += &format!("{:?}", rig.client.logout(&token).await?);
    rig.check_text(&shown)?;
    ensure!(!shown.contains(&attempt.to_cookie()), "{shown}");
    Ok(())
}

/// This crate logs almost nothing itself. The libraries below it do, when somebody turns that on.
#[tokio::test]
async fn the_most_talkative_log_reveals_nothing() -> Result<()> {
    let log = Log::default();
    let writer = log.clone();
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(move || writer.clone())
        .init();
    let mut rig = Rig::new().await?;
    rig.client = client_asking(&rig.provider, "openid offline_access")?;
    // Userinfo too, for the access token.
    rig.provider.misbehave(Misbehaviour::NoClaim("groups"));
    let refresh = rig.sign_in().await??.refresh.context("no refresh token")?;
    rig.client.refresh(&refresh, &rig.who.subject).await?;
    for rule in [
        Misbehaviour::EchoedRequest,
        Misbehaviour::ForeignKey,
        Misbehaviour::Claim("exp", json!("ana@example.test")),
        Misbehaviour::At(Endpoint::Token, Trouble::Redirect),
        Misbehaviour::At(Endpoint::Token, Trouble::TooLarge),
        Misbehaviour::Down,
    ] {
        rig.refusal(&[rule]).await?;
    }
    let text = log.text();
    ensure!(
        text.contains("starting new connection"),
        "nothing was logged"
    );
    rig.check_text(&text)
}
