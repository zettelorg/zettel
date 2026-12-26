//! The provider's discovery document.

use url::Url;

use crate::Error;
use crate::address::{Reach, shown};
use crate::object::Object;

/// How the client secret travels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SecretIn {
    Header,
    Body,
}

/// Whether every callback of this provider says who sent it (RFC 9207).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CallbackIssuer {
    Promised,
    NotPromised,
}

pub(crate) struct Metadata {
    pub(crate) authorization_endpoint: Url,
    pub(crate) token_endpoint: Url,
    pub(crate) jwks_uri: Url,
    pub(crate) userinfo_endpoint: Option<Url>,
    pub(crate) end_session_endpoint: Option<Url>,
    pub(crate) secret_in: SecretIn,
    pub(crate) callback_issuer: CallbackIssuer,
}

impl Metadata {
    pub(crate) fn read(body: &[u8], issuer: &str, reach: Reach) -> Result<Self, Error> {
        let document = Object::read("its discovery document", body)?;
        check_issuer(&document, issuer)?;
        check_pkce(&document)?;
        let endpoint = |name| reach.allow(name, document.text(name)?);
        let optional = |name| {
            let address = document.optional_text(name)?;
            address
                .map(|address| reach.allow(name, address))
                .transpose()
        };
        Ok(Self {
            authorization_endpoint: endpoint("authorization_endpoint")?,
            token_endpoint: endpoint("token_endpoint")?,
            jwks_uri: endpoint("jwks_uri")?,
            userinfo_endpoint: optional("userinfo_endpoint")?,
            end_session_endpoint: optional("end_session_endpoint")?,
            secret_in: secret_in(&document)?,
            callback_issuer: callback_issuer(&document)?,
        })
    }
}

/// The document must be about the configured issuer, character for character.
fn check_issuer(document: &Object, issuer: &str) -> Result<(), Error> {
    let found = document.text("issuer")?;
    if found == issuer {
        return Ok(());
    }
    Err(Error::Invalid(format!(
        "it calls itself {}, but the configured issuer is {issuer}",
        shown(found)
    )))
}

/// A provider that lists its PKCE methods must know the one this client uses. Many say nothing.
fn check_pkce(document: &Object) -> Result<(), Error> {
    match document.optional_texts("code_challenge_methods_supported")? {
        Some(methods) if !methods.contains(&"S256") => {
            Err(Error::invalid("it does not support PKCE with S256"))
        }
        Some(_) | None => Ok(()),
    }
}

/// The standard's default is the header, which is also preferred if there is a choice.
fn secret_in(document: &Object) -> Result<SecretIn, Error> {
    let methods = document.optional_texts("token_endpoint_auth_methods_supported")?;
    match methods {
        None => Ok(SecretIn::Header),
        Some(all) if all.contains(&"client_secret_basic") => Ok(SecretIn::Header),
        Some(all) if all.contains(&"client_secret_post") => Ok(SecretIn::Body),
        Some(_) => Err(Error::invalid("it accepts no client secret")),
    }
}

fn callback_issuer(document: &Object) -> Result<CallbackIssuer, Error> {
    let name = "authorization_response_iss_parameter_supported";
    match document.get(name).map(serde_json::Value::as_bool) {
        None | Some(Some(false)) => Ok(CallbackIssuer::NotPromised),
        Some(Some(true)) => Ok(CallbackIssuer::Promised),
        Some(None) => Err(document.unusable(name)),
    }
}

/// Checks the `iss` parameter of a callback, so that the code of one provider is never sent to
/// another. It must be right when it is there, and be there when it was promised.
pub(crate) fn check_callback_issuer(
    found: Option<&str>,
    promise: CallbackIssuer,
    issuer: &str,
) -> Result<(), Error> {
    match (found, promise) {
        (None, CallbackIssuer::NotPromised) => Ok(()),
        (None, CallbackIssuer::Promised) => {
            Err(Error::invalid("the callback does not name the provider"))
        }
        (Some(found), _) if found == issuer => Ok(()),
        (Some(_), _) => Err(Error::invalid("the callback names another provider")),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const ISSUER: &str = "https://auth.example.test/application/o/zettel/";

    fn document() -> Value {
        json!({
            "issuer": ISSUER,
            "authorization_endpoint": "https://auth.example.test/authorize/",
            "token_endpoint": "https://auth.example.test/token/",
            "jwks_uri": "https://auth.example.test/jwks/",
            "userinfo_endpoint": "https://auth.example.test/userinfo/",
            "end_session_endpoint": "https://auth.example.test/end/",
        })
    }

    fn read(name: &str, value: Value) -> Result<Metadata, Error> {
        let mut document = document();
        document[name] = value;
        Metadata::read(document.to_string().as_bytes(), ISSUER, Reach::Network)
    }

    #[test]
    fn a_good_document_is_read() {
        let it = read("extra", json!(1)).unwrap();
        assert_eq!(it.token_endpoint.path(), "/token/");
        assert_eq!(it.secret_in, SecretIn::Header);
        assert_eq!(it.callback_issuer, CallbackIssuer::NotPromised);
        let it = read("userinfo_endpoint", Value::Null).unwrap();
        assert!(it.userinfo_endpoint.is_none());
    }

    #[test]
    fn it_must_be_about_the_configured_issuer() {
        for wrong in [
            json!("https://auth.example.test/application/o/zettel"),
            json!("https://evil.test/"),
            json!(1),
            Value::Null,
        ] {
            assert!(read("issuer", wrong.clone()).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_password_in_the_issuer_is_not_repeated() {
        for issuer in ["https://ana:hunter2@evil.test/", "hunter2"] {
            let error = read("issuer", json!(issuer)).err().unwrap().to_string();
            assert!(!error.contains("hunter2"), "{error}");
        }
        let error = read("issuer", json!("https://evil.test/")).err().unwrap();
        assert!(error.to_string().contains("https://evil.test/"), "{error}");
    }

    #[test]
    fn every_endpoint_obeys_the_address_rule() {
        for name in [
            "authorization_endpoint",
            "token_endpoint",
            "jwks_uri",
            "userinfo_endpoint",
            "end_session_endpoint",
        ] {
            for wrong in [
                "http://auth.example.test/",
                "http://127.0.0.1/",
                "http://169.254.169.254/",
                "file:///etc/passwd",
                "javascript:alert(1)",
            ] {
                let error = read(name, json!(wrong)).err().unwrap();
                assert!(error.to_string().contains(name), "{error}");
            }
            assert!(read(name, json!(1)).is_err(), "{name}");
        }
        for name in ["authorization_endpoint", "token_endpoint", "jwks_uri"] {
            assert!(read(name, Value::Null).is_err(), "{name}");
        }
    }

    #[test]
    fn the_secret_travels_in_a_way_the_provider_accepts() {
        let secret_in = |methods: Value| {
            read("token_endpoint_auth_methods_supported", methods).map(|it| it.secret_in)
        };
        let both = json!(["client_secret_post", "client_secret_basic"]);
        assert_eq!(secret_in(both), Ok(SecretIn::Header));
        let body = json!(["client_secret_post"]);
        assert_eq!(secret_in(body), Ok(SecretIn::Body));
        assert!(secret_in(json!(["private_key_jwt", "none"])).is_err());
        assert!(secret_in(json!("client_secret_basic")).is_err());
    }

    #[test]
    fn pkce_with_s256_must_not_be_ruled_out() {
        let name = "code_challenge_methods_supported";
        assert!(read(name, json!(["plain", "S256"])).is_ok());
        assert!(read(name, json!(["plain"])).is_err());
        assert!(read(name, json!([])).is_err());
    }

    #[test]
    fn a_callback_names_this_provider_or_nobody_unless_promised() {
        use CallbackIssuer::{NotPromised, Promised};

        assert!(check_callback_issuer(None, NotPromised, ISSUER).is_ok());
        assert!(check_callback_issuer(None, Promised, ISSUER).is_err());
        for promise in [NotPromised, Promised] {
            assert!(check_callback_issuer(Some(ISSUER), promise, ISSUER).is_ok());
            assert!(check_callback_issuer(Some("https://evil.test/"), promise, ISSUER).is_err());
            assert!(check_callback_issuer(Some(""), promise, ISSUER).is_err());
        }
        let name = "authorization_response_iss_parameter_supported";
        assert_eq!(read(name, json!(true)).unwrap().callback_issuer, Promised);
        assert!(read(name, json!("true")).is_err());
    }
}
