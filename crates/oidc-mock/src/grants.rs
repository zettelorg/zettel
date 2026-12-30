//! The rules of the code flow, as a real provider keeps them.

use std::collections::HashMap;

use anyhow::{Context as _, Result, ensure};
use base64::Engine as _;
use base64::prelude::{BASE64_STANDARD, BASE64_URL_SAFE_NO_PAD};
use ring::digest;
use url::{Url, form_urlencoded};

use crate::{CLIENT_ID, Persona};

pub(crate) type Form = HashMap<String, String>;

/// A sign-in address that was accepted.
#[derive(Debug, Clone)]
pub(crate) struct Request {
    pub(crate) nonce: String,
    pub(crate) scope: String,
    state: String,
    challenge: String,
    redirect_uri: String,
}

/// What a code stands for.
#[derive(Debug, Clone)]
pub(crate) struct Grant {
    pub(crate) request: Request,
    pub(crate) who: Persona,
}

#[derive(Debug, Default)]
pub(crate) struct Grants {
    codes: HashMap<String, Grant>,
    access_tokens: HashMap<String, Persona>,
}

/// Why the token endpoint says no, in the words of RFC 6749.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    InvalidRequest,
    InvalidClient,
    InvalidGrant,
    UnsupportedGrantType,
}

/// What the token endpoint was asked for, once the client has proven who it is.
#[derive(Debug, Clone)]
pub(crate) enum Granted {
    Code(Grant),
    /// The person as the provider knows them now. There may be another refresh token, for the next time.
    Refreshed(Persona, String),
}

impl Request {
    /// Checks the address of a sign-in against the registration.
    pub(crate) fn read(url: &str, redirect_uris: &[String]) -> Result<Self> {
        let url = Url::parse(url)?;
        let mut fields = Form::new();
        for (name, value) in url.query_pairs() {
            let twice = fields.insert(name.to_string(), value.to_string());
            ensure!(twice.is_none(), "{name} is there twice");
        }
        let field = |name: &str| {
            let value = fields.get(name).filter(|value| !value.is_empty());
            value.cloned().with_context(|| format!("{name} is missing"))
        };
        ensure!(field("response_type")? == "code", "wrong response type");
        ensure!(field("client_id")? == CLIENT_ID, "unknown client");
        let redirect_uri = field("redirect_uri")?;
        ensure!(
            redirect_uris.contains(&redirect_uri),
            "this redirect address is not registered"
        );
        let scope = field("scope")?;
        ensure!(scope.split(' ').any(|one| one == "openid"), "no openid");
        ensure!(
            field("code_challenge_method")? == "S256",
            "PKCE without S256"
        );
        let challenge = field("code_challenge")?;
        ensure!(challenge.len() == 43, "malformed code challenge");
        Ok(Self {
            nonce: field("nonce")?,
            state: field("state")?,
            scope,
            challenge,
            redirect_uri,
        })
    }

    pub(crate) fn secrets(&self) -> [String; 2] {
        [self.nonce.clone(), self.state.clone()]
    }

    pub(crate) fn callback(&self, code: &str) -> Result<Url> {
        let mut url = Url::parse(&self.redirect_uri)?;
        url.query_pairs_mut()
            .append_pair("code", code)
            .append_pair("state", &self.state);
        Ok(url)
    }
}

impl Grants {
    pub(crate) fn add(&mut self, code: String, request: Request, who: Persona) {
        self.codes.insert(code, Grant { request, who });
    }

    /// Trades a code. It is gone afterwards, whatever the outcome.
    pub(crate) fn redeem(&mut self, form: &Form) -> Result<Grant, Refusal> {
        let field = |name: &str| form.get(name).ok_or(Refusal::InvalidRequest);
        if field("grant_type")? != "authorization_code" {
            return Err(Refusal::UnsupportedGrantType);
        }
        let (code, verifier) = (field("code")?, field("code_verifier")?);
        let redirect_uri = field("redirect_uri")?;
        let grant = self.codes.remove(code).ok_or(Refusal::InvalidGrant)?;
        let hash = digest::digest(&digest::SHA256, verifier.as_bytes());
        let proven = BASE64_URL_SAFE_NO_PAD.encode(hash) == grant.request.challenge;
        if !proven || *redirect_uri != grant.request.redirect_uri {
            return Err(Refusal::InvalidGrant);
        }
        Ok(grant)
    }

    pub(crate) fn add_access(&mut self, token: String, who: Persona) {
        self.access_tokens.insert(token, who);
    }

    pub(crate) fn who_has(&self, token: &str) -> Option<&Persona> {
        self.access_tokens.get(token)
    }
}

/// Checks the client secret, in the header or the form but not in both. `methods` are the ways the
/// discovery document offers.
pub(crate) fn authenticate(
    header: Option<&str>,
    form: &Form,
    (methods, client_secret): (&[&str], &str),
) -> Result<(), Refusal> {
    let posted = form
        .get("client_id")
        .cloned()
        .zip(form.get("client_secret").cloned());
    let (method, (id, secret)) = match (header.and_then(basic), posted) {
        (Some(_), Some(_)) => return Err(Refusal::InvalidRequest),
        (Some(basic), None) => ("client_secret_basic", basic),
        (None, Some(posted)) => ("client_secret_post", posted),
        (None, None) => return Err(Refusal::InvalidClient),
    };
    if methods.contains(&method) && id == CLIENT_ID && secret == client_secret {
        return Ok(());
    }
    Err(Refusal::InvalidClient)
}

/// RFC 6749, 2.3.1: id and secret are encoded before they are joined.
fn basic(header: &str) -> Option<(String, String)> {
    let joined = BASE64_STANDARD
        .decode(header.strip_prefix("Basic ")?)
        .ok()?;
    let joined = String::from_utf8(joined).ok()?;
    let (id, secret) = joined.split_once(':')?;
    Some((decode(id)?, decode(secret)?))
}

/// Undoes `%20`, but leaves `+` as it is, like authentik.
fn decode(text: &str) -> Option<String> {
    let pair = format!("it={}", text.replace('+', "%2B"));
    let mut pairs = form_urlencoded::parse(pair.as_bytes());
    let (_, value) = pairs.next()?;
    pairs.next().is_none().then(|| value.into_owned())
}

impl Refusal {
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::InvalidRequest => "invalid_request",
            Self::InvalidClient => "invalid_client",
            Self::InvalidGrant => "invalid_grant",
            Self::UnsupportedGrantType => "unsupported_grant_type",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REDIRECT: &str = "https://notes.test/callback";
    /// The pair of RFC 7636, appendix B.
    const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
    const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
    const SECRET: &str = "s +/:%&=é";

    fn address(name: &str, value: &str) -> String {
        let mut url = Url::parse("http://127.0.0.1/authorize/").unwrap();
        for (field, good) in [
            ("response_type", "code"),
            ("client_id", CLIENT_ID),
            ("redirect_uri", REDIRECT),
            ("scope", "openid email"),
            ("state", "s"),
            ("nonce", "n"),
            ("code_challenge", CHALLENGE),
            ("code_challenge_method", "S256"),
        ] {
            let value = if field == name { value } else { good };
            url.query_pairs_mut().append_pair(field, value);
        }
        url.into()
    }

    fn request(name: &str, value: &str) -> Result<Request> {
        Request::read(&address(name, value), &[REDIRECT.to_owned()])
    }

    fn form(name: &str, value: &str) -> Form {
        let mut form = Form::from([
            ("grant_type".to_owned(), "authorization_code".to_owned()),
            ("code".to_owned(), "c".to_owned()),
            ("code_verifier".to_owned(), VERIFIER.to_owned()),
            ("redirect_uri".to_owned(), REDIRECT.to_owned()),
        ]);
        form.insert(name.to_owned(), value.to_owned());
        form
    }

    fn grants() -> Grants {
        let mut grants = Grants::default();
        let request = request("", "").unwrap();
        grants.add("c".to_owned(), request, Persona::new("ana"));
        grants
    }

    #[test]
    fn a_sign_in_that_breaks_the_registration_is_refused() {
        assert!(request("", "").is_ok());
        for (name, wrong) in [
            ("response_type", "token"),
            ("client_id", "other"),
            ("redirect_uri", "https://notes.test/callback/"),
            ("redirect_uri", "https://evil.test/callback"),
            ("scope", "email"),
            ("state", ""),
            ("nonce", ""),
            ("code_challenge", ""),
            ("code_challenge", "short"),
            ("code_challenge_method", "plain"),
        ] {
            assert!(request(name, wrong).is_err(), "{name}={wrong}");
        }
        let twice = format!("{}&state=other", address("", ""));
        assert!(Request::read(&twice, &[REDIRECT.to_owned()]).is_err());
        assert!(Request::read(&address("", ""), &[]).is_err());
    }

    #[test]
    fn a_code_works_once() {
        let mut grants = grants();
        assert_eq!(grants.redeem(&form("", "")).unwrap().who.username, "ana");
        let again = grants.redeem(&form("", ""));
        assert_eq!(again.unwrap_err(), Refusal::InvalidGrant);
    }

    #[test]
    fn a_wrong_verifier_or_redirect_address_uses_the_code_up() {
        for (name, wrong) in [
            ("code_verifier", CHALLENGE),
            ("code_verifier", ""),
            ("redirect_uri", "https://notes.test/other"),
        ] {
            let mut grants = grants();
            let refused = grants.redeem(&form(name, wrong));
            assert_eq!(refused.unwrap_err(), Refusal::InvalidGrant, "{name}");
            assert!(grants.redeem(&form("", "")).is_err(), "{name}");
        }
        let password = grants().redeem(&form("grant_type", "password"));
        assert_eq!(password.unwrap_err(), Refusal::UnsupportedGrantType);
        let mut incomplete = form("", "");
        incomplete.remove("code_verifier");
        let refused = grants().redeem(&incomplete);
        assert_eq!(refused.unwrap_err(), Refusal::InvalidRequest);
    }

    #[test]
    fn the_client_secret_is_checked_wherever_it_is() {
        let both = &["client_secret_basic", "client_secret_post"][..];
        let encode = |text: &str| {
            let encoded: String = form_urlencoded::byte_serialize(text.as_bytes()).collect();
            encoded.replace('+', "%20")
        };
        let header = |id: &str, secret: &str| {
            let joined = format!("{}:{}", encode(id), encode(secret));
            format!("Basic {}", BASE64_STANDARD.encode(joined))
        };
        let posted = |secret: &str| {
            let mut form = form("client_id", CLIENT_ID);
            form.insert("client_secret".to_owned(), secret.to_owned());
            form
        };
        let (good, none) = (header(CLIENT_ID, SECRET), form("", ""));
        let check = |header: Option<&str>, form: &Form| authenticate(header, form, (both, SECRET));
        assert_eq!(check(Some(&good), &none), Ok(()));
        assert_eq!(check(None, &posted(SECRET)), Ok(()));

        let invalid = Err(Refusal::InvalidClient);
        assert_eq!(check(None, &none), invalid);
        assert_eq!(check(None, &posted("wrong")), invalid);
        assert_eq!(check(Some(&header("other", SECRET)), &none), invalid);
        assert_eq!(check(Some(&header(CLIENT_ID, "wrong")), &none), invalid);
        // A space as `+` is not undone.
        let plus = form_urlencoded::byte_serialize(SECRET.as_bytes()).collect::<String>();
        let plus = BASE64_STANDARD.encode(format!("{CLIENT_ID}:{plus}"));
        assert_eq!(check(Some(&format!("Basic {plus}")), &none), invalid);
        let raw = BASE64_STANDARD.encode(format!("{CLIENT_ID}:{SECRET}"));
        assert_eq!(check(Some(&format!("Basic {raw}")), &none), invalid);
        assert_eq!(
            check(Some(&good), &posted(SECRET)),
            Err(Refusal::InvalidRequest)
        );

        let only_post = (&["client_secret_post"][..], SECRET);
        assert_eq!(authenticate(Some(&good), &none, only_post), invalid);
    }
}
