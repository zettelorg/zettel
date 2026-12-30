use std::fmt;

use url::Url;

use crate::address::Reach;

/// This server's registration at one provider, as somebody wrote it down.
#[derive(Clone, Copy)]
pub struct Registration<'a> {
    /// Exactly as the provider writes it, a final `/` included.
    pub issuer: &'a str,
    pub client_id: &'a str,
    pub client_secret: &'a str,
    /// Separated by spaces.
    pub scopes: &'a str,
    /// Where the provider sends the browser back to.
    pub redirect_uri: &'a str,
    /// Usually empty. A token for anybody but this client is refused, unless they are named here.
    pub other_audiences: &'a [&'a str],
}

/// What is wrong with a [`Registration`]. It never contains the secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SettingsError {
    #[error("the issuer must be an https address without a user name, ? or #")]
    Issuer,
    #[error("the client id is empty")]
    ClientId,
    #[error("the client secret is empty")]
    ClientSecret,
    #[error("the scopes must include openid")]
    Scopes,
    #[error("the redirect address must be an https address without a user name or #")]
    RedirectUri,
}

/// A [`Registration`] that was checked, so that a [`crate::Client`] can always be made from it.
#[derive(Clone)]
pub struct Settings {
    pub(crate) issuer: String,
    pub(crate) discovery: Url,
    pub(crate) reach: Reach,
    pub(crate) client_id: String,
    pub(crate) client_secret: String,
    pub(crate) scopes: String,
    pub(crate) redirect_uri: String,
    pub(crate) other_audiences: Vec<String>,
}

/// The scope of a refresh token that outlives the session at the provider (OpenID Connect, 11).
pub(crate) const OFFLINE_ACCESS: &str = "offline_access";

impl Settings {
    /// Whether the scopes ask the provider to let this server ask again without the person. A refresh token that
    /// comes without that ends with their session there, so what became of it says nothing about them.
    #[must_use]
    pub fn asks_to_ask_again(&self) -> bool {
        self.scopes.split(' ').any(|scope| scope == OFFLINE_ACCESS)
    }

    /// # Errors
    ///
    /// Fails if the client could never work with these values, and says which one is wrong. The
    /// provider is not asked.
    pub fn new(registration: Registration<'_>) -> Result<Self, SettingsError> {
        let it = registration;
        let (reach, discovery) = discovery(it.issuer).ok_or(SettingsError::Issuer)?;
        if it.client_id.is_empty() {
            return Err(SettingsError::ClientId);
        }
        if it.client_secret.is_empty() {
            return Err(SettingsError::ClientSecret);
        }
        if !it.scopes.split(' ').any(|scope| scope == "openid") {
            return Err(SettingsError::Scopes);
        }
        // Codes travel to this address, so it is held to the same rule (RFC 9700, 2.6).
        let redirect = Reach::ThisMachine.allow("the redirect address", it.redirect_uri);
        if redirect.is_err() {
            return Err(SettingsError::RedirectUri);
        }
        Ok(Self {
            issuer: it.issuer.to_owned(),
            discovery,
            reach,
            client_id: it.client_id.to_owned(),
            client_secret: it.client_secret.to_owned(),
            scopes: it.scopes.to_owned(),
            redirect_uri: it.redirect_uri.to_owned(),
            other_audiences: it.other_audiences.iter().map(|&a| a.to_owned()).collect(),
        })
    }
}

/// Where the provider lives, and the address of its discovery document.
fn discovery(issuer: &str) -> Option<(Reach, Url)> {
    let url = Url::parse(issuer).ok()?;
    let reach = Reach::of_issuer(&url);
    reach.allow("the issuer", issuer).ok()?;
    if url.query().is_some() {
        return None;
    }
    let base = issuer.strip_suffix('/').unwrap_or(issuer);
    let document = Url::parse(&format!("{base}/.well-known/openid-configuration")).ok()?;
    Some((reach, document))
}

impl fmt::Debug for Registration<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Registration")
            .field("issuer", &self.issuer)
            .field("client_id", &self.client_id)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for Settings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Settings")
            .field("issuer", &self.issuer)
            .field("client_id", &self.client_id)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: Registration<'_> = Registration {
        issuer: "https://auth.example.test/application/o/zettel/",
        client_id: "zettel",
        client_secret: "hunter2",
        scopes: "openid profile email",
        redirect_uri: "https://notes.example.test/api/auth/sso/oidc/callback",
        other_audiences: &[],
    };

    fn issuer(issuer: &str) -> Result<Settings, SettingsError> {
        Settings::new(Registration { issuer, ..GOOD })
    }

    #[test]
    fn the_discovery_address_follows_from_the_issuer() {
        for (given, expected) in [
            (
                GOOD.issuer,
                "/application/o/zettel/.well-known/openid-configuration",
            ),
            (
                "https://auth.example.test",
                "/.well-known/openid-configuration",
            ),
            (
                "https://auth.example.test/",
                "/.well-known/openid-configuration",
            ),
        ] {
            assert_eq!(issuer(given).unwrap().discovery.path(), expected);
            assert_eq!(issuer(given).unwrap().issuer, given);
        }
    }

    #[test]
    fn an_issuer_this_client_would_not_talk_to_is_refused() {
        assert!(issuer("http://127.0.0.1:9000/").is_ok());
        for wrong in [
            "",
            "auth",
            "http://auth.example.test/",
            "https://auth.example.test/?x=1",
            "https://auth.example.test/#x",
            "https://ana:pw@auth.example.test/",
            "ftp://auth.example.test/",
        ] {
            assert_eq!(issuer(wrong).err(), Some(SettingsError::Issuer), "{wrong}");
        }
    }

    #[test]
    fn each_mistake_is_named() {
        let error = |it: Registration<'_>| Settings::new(it).err();
        assert_eq!(error(GOOD), None);
        let it = Registration {
            client_id: "",
            ..GOOD
        };
        assert_eq!(error(it), Some(SettingsError::ClientId));
        let it = Registration {
            client_secret: "",
            ..GOOD
        };
        assert_eq!(error(it), Some(SettingsError::ClientSecret));
        let it = Registration {
            scopes: "profile openids",
            ..GOOD
        };
        assert_eq!(error(it), Some(SettingsError::Scopes));
        for redirect_uri in ["", "/cb", "https://a.test/#x", "http://192.168.1.5/cb"] {
            let it = Registration {
                redirect_uri,
                ..GOOD
            };
            assert_eq!(error(it), Some(SettingsError::RedirectUri));
        }
    }

    #[test]
    fn debug_shows_no_secret() {
        let text = format!("{GOOD:?} {:?}", Settings::new(GOOD).unwrap());
        assert!(
            text.contains("zettel") && !text.contains("hunter2"),
            "{text}"
        );
    }
}
