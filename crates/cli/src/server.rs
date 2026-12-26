//! The address of a server, which is all that a token or a session is good for.

use std::fmt;
use std::net::IpAddr;

use reqwest::Url;

/// Scheme, host and port. Two of these are equal only if a credential for one may go to the other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Server(Url);

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum AddressError {
    #[error("the address of a server looks like https://notes.example.org")]
    NotAnAddress,
    #[error(
        "the address of a server has no user name, path or anything after it, only https://, the name and perhaps a port"
    )]
    TooMuch,
}

impl Server {
    pub(crate) fn parse(address: &str) -> Result<Self, AddressError> {
        let Ok(url) = Url::parse(address.trim()) else {
            return Err(AddressError::NotAnAddress);
        };
        if !matches!(url.scheme(), "http" | "https") || url.host().is_none() {
            return Err(AddressError::NotAnAddress);
        }
        let has_more = !url.username().is_empty()
            || url.password().is_some()
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some();
        if has_more {
            return Err(AddressError::TooMuch);
        }
        Ok(Self(url))
    }

    pub(crate) fn url(&self) -> &Url {
        &self.0
    }

    /// As a browser writes it in `Origin`: without a port that goes without saying.
    pub(crate) fn origin(&self) -> String {
        self.0.origin().ascii_serialization()
    }

    pub(crate) fn is_encrypted(&self) -> bool {
        self.0.scheme() == "https"
    }

    /// Whether what is sent there never leaves this machine.
    pub(crate) fn is_this_machine(&self) -> bool {
        let host = self.0.host_str().unwrap_or_default();
        let address = host.trim_start_matches('[').trim_end_matches(']').parse();
        host == "localhost" || address.is_ok_and(|address: IpAddr| address.is_loopback())
    }

    /// An address on this server for `path`, which begins with `/api/` and may have a query. `None` if
    /// it leads anywhere else, whatever tricks it was written with.
    pub(crate) fn at(&self, path: &str) -> Option<Url> {
        let url = self.0.join(path).ok()?;
        let is_ours = path.starts_with("/api/")
            && url.origin() == self.0.origin()
            && url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none()
            && url.path().starts_with("/api/");
        is_ours.then_some(url)
    }
}

impl fmt::Display for Server {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.origin())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(address: &str) -> Server {
        Server::parse(address).unwrap()
    }

    #[test]
    fn an_address_is_only_an_origin() {
        assert_eq!(
            server(" HTTPS://Notes.Example.org:443/ ").origin(),
            "https://notes.example.org"
        );
        assert_eq!(
            server("http://localhost:8080").to_string(),
            "http://localhost:8080"
        );
        for wrong in [
            "notes.example.org",
            "localhost:8080",
            "ftp://example.org",
            "",
            "https://",
        ] {
            assert_eq!(
                Server::parse(wrong),
                Err(AddressError::NotAnAddress),
                "{wrong}"
            );
        }
        for more in [
            "https://ana@example.org",
            "https://:pw@example.org",
            "https://example.org/zettel",
            "https://example.org/?a",
            "https://example.org/#a",
        ] {
            assert_eq!(Server::parse(more), Err(AddressError::TooMuch), "{more}");
        }
    }

    #[test]
    fn servers_are_equal_only_in_scheme_host_and_port() {
        assert_eq!(
            server("https://a.example"),
            server("https://A.example:443/")
        );
        for other in [
            "http://a.example",
            "https://a.example:8443",
            "https://b.example",
        ] {
            assert_ne!(server("https://a.example"), server(other));
        }
    }

    #[test]
    fn this_machine_is_known_by_its_names() {
        for here in [
            "http://localhost:1",
            "http://127.0.0.1",
            "http://127.9.9.9",
            "http://[::1]:80",
        ] {
            assert!(server(here).is_this_machine(), "{here}");
        }
        for elsewhere in [
            "http://192.0.2.1",
            "http://localhost.example.org",
            "http://127.0.0.1.example.org",
            "http://[::2]",
            "http://0.0.0.0",
        ] {
            assert!(!server(elsewhere).is_this_machine(), "{elsewhere}");
        }
    }

    #[test]
    fn a_path_never_leads_to_another_host() {
        let server = server("https://a.example");
        let good = server.at("/api/pages?after=1").unwrap();
        assert_eq!(good.as_str(), "https://a.example/api/pages?after=1");
        for bad in [
            "//evil.example/api/x",
            "/\\evil.example/api/x",
            "https://evil.example/api/x",
            "/\t/evil.example/api/x",
            "/api/../x",
            "/api/%2e%2e/x",
            "/api",
            "api/x",
            "/api/x#a",
            "",
        ] {
            assert_eq!(server.at(bad), None, "{bad}");
        }
    }
}
