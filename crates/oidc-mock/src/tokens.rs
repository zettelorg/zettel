use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Result;
use serde_json::{Map, Value, json};

use crate::signer::random_text;
use crate::{CLIENT_ID, Persona, Shared, State};

/// Whose sessions are over.
#[derive(Debug, Clone, Copy)]
pub enum Ended<'a> {
    /// The one session of this person, named by `sub` and `sid` together, as authentik does it.
    SessionOf(&'a Persona),
    /// The one session, named by `sid` alone.
    Session(&'a Persona),
    /// Every session of this person, named by `sub` alone.
    AllOf(&'a Persona),
}

pub(crate) fn now() -> Result<i64> {
    let since = SystemTime::now().duration_since(UNIX_EPOCH)?;
    Ok(i64::try_from(since.as_secs())?)
}

/// What both kinds of token say.
fn common(issuer: &str, lifetime: i64) -> Result<Map<String, Value>> {
    let now = now()?;
    let claims = json!({
        "iss": issuer,
        "aud": CLIENT_ID,
        "iat": now,
        "exp": now + lifetime,
        "jti": random_text()?,
    });
    Ok(claims.as_object().cloned().unwrap_or_default())
}

/// `nonce` is that of the sign-in. An answer to a refresh token belongs to none, and has none, like authentik's.
pub(crate) fn id_claims(
    issuer: &str,
    who: &Persona,
    nonce: Option<&str>,
) -> Result<Map<String, Value>> {
    let mut claims = common(issuer, 300)?;
    claims.extend(who.claims());
    claims.insert("sid".to_owned(), json!(who.session));
    if let Some(nonce) = nonce {
        claims.insert("nonce".to_owned(), json!(nonce));
    }
    claims.insert("auth_time".to_owned(), json!(now()? - who.logged_in_ago));
    claims.insert(
        "acr".to_owned(),
        json!("goauthentik.io/providers/oauth2/default"),
    );
    claims.insert("amr".to_owned(), json!(["pwd"]));
    Ok(claims)
}

pub(crate) fn logout_claims(issuer: &str, ended: Ended<'_>) -> Result<Map<String, Value>> {
    let mut claims = common(issuer, 3600)?;
    let event = "http://schemas.openid.net/event/backchannel-logout";
    claims.insert("events".to_owned(), json!({ event: {} }));
    let (subject, session) = match ended {
        Ended::SessionOf(who) => (Some(&who.subject), Some(&who.session)),
        Ended::Session(who) => (None, Some(&who.session)),
        Ended::AllOf(who) => (Some(&who.subject), None),
    };
    if let Some(subject) = subject {
        claims.insert("sub".to_owned(), json!(subject));
    }
    if let Some(session) = session {
        claims.insert("sid".to_owned(), json!(session));
    }
    Ok(claims)
}

impl Shared {
    pub(crate) fn sign(
        &self,
        state: &mut State,
        typ: &str,
        claims: Map<String, Value>,
    ) -> Result<String> {
        let rules = (state.misbehaviour.as_slice(), self.client_secret.as_str());
        let token = state.signer.sign(typ, claims, rules)?;
        let parts = token.split('.').skip(1).filter(|part| !part.is_empty());
        // The parts too: an error could contain one of them alone.
        state.secrets.extend(parts.map(str::to_owned));
        state.secrets.push(token.clone());
        Ok(token)
    }
}
