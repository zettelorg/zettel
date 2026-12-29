//! Where a provider is, as an admin of the server has entered it.
//!
//! That admin may name an address in the network of the server: a model on a machine at home is there. Nobody else
//! may enter one, or they could have the server ask what only the server can reach.
//!
//! Whose an address is, which schemes it may have and where no provider can be, is said by `zettel-reach` and
//! nowhere here: its door for providers reads the address, and looks at what a name leads to when somebody connects
//! (`network.rs`).

use std::fmt;

use url::Url;
use zettel_reach::{NoProvider, Provider, Side};

/// The longest address.
const LONGEST: usize = 500;

/// What a request begins with: `https://api.example.org/v1`.
#[derive(Clone, PartialEq, Eq)]
pub struct Address {
    url: Url,
    /// The same address as the door has read it, which every connection to it goes through.
    door: Provider,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BadAddress {
    #[error("an address begins with https:// or http:// and has a name or a number after it")]
    NotAnAddress,
    #[error(
        "a name, a password, a `?` or a `#` cannot be in the address. The key goes in its own field"
    )]
    HasMore,
    #[error(
        "without https anybody on the way could read the key and the text. http:// is only for the network of \
         this server"
    )]
    NeedsHttps,
    #[error("no provider is at this address")]
    Forbidden,
}

impl From<NoProvider> for BadAddress {
    fn from(refused: NoProvider) -> Self {
        match refused {
            NoProvider::NotAnAddress => Self::NotAnAddress,
            NoProvider::NeedsHttps => Self::NeedsHttps,
            NoProvider::NobodyThere => Self::Forbidden,
        }
    }
}

impl Address {
    /// # Errors
    ///
    /// See [`BadAddress`], whose words never repeat what was entered.
    pub fn parse(raw: &str) -> Result<Self, BadAddress> {
        let raw = raw.trim();
        if raw.len() > LONGEST {
            return Err(BadAddress::NotAnAddress);
        }
        let mut url = Url::parse(raw).map_err(|_error| BadAddress::NotAnAddress)?;
        // The door says what an address is. What is none at all is said first, then what must not be in one.
        let door = Provider::read(&url).map_err(BadAddress::from);
        let has_more = !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some();
        if has_more && door != Err(BadAddress::NotAnAddress) {
            return Err(BadAddress::HasMore);
        }
        let door = door?;
        let path = url.path().trim_end_matches('/').to_owned();
        url.set_path(&path);
        Ok(Self { url, door })
    }

    /// The scheme, the name and the port: what a person agrees to, and what a key is for.
    #[must_use]
    pub fn origin(&self) -> String {
        self.url.origin().ascii_serialization()
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        self.url.as_str()
    }

    /// Whose machine answers, for the person whose text goes there. It goes by the name or the number alone, and
    /// says [`Side::Outside`] if in doubt. What a name turns out to be has to fit when somebody connects: see
    /// `network.rs`.
    #[must_use]
    pub fn side(&self) -> Side {
        self.door.side()
    }

    /// What looks at every address that this one turns out to have.
    pub(crate) fn door(&self) -> &Provider {
        &self.door
    }

    pub(crate) fn url(&self) -> &Url {
        &self.url
    }

    /// `path` below this address.
    pub(crate) fn below(&self, path: &str) -> Url {
        let mut url = self.url.clone();
        url.set_path(&format!("{}/{path}", self.url.path().trim_end_matches('/')));
        url
    }
}

impl fmt::Debug for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
#[path = "address_tests.rs"]
mod tests;
