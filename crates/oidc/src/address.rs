//! Which addresses this client talks to. All but the issuer come from the provider's documents.

use url::Url;
use zettel_reach::Place;

use crate::Error;
use crate::error::quote;

/// Where the provider lives, by its configured issuer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reach {
    /// Anywhere else: `https` only. Everything the client trusts about a provider rests on it.
    Network,
    /// On this machine, for tests and development: plain `http` to this machine is fine too.
    ThisMachine,
}

impl Reach {
    pub(crate) fn of_issuer(issuer: &Url) -> Self {
        if is_this_machine(issuer) {
            Self::ThisMachine
        } else {
            Self::Network
        }
    }

    /// Reads an address and refuses all but `https`, with the one exception above. A private
    /// address is fine, because that is where a home server's provider lives.
    pub(crate) fn allow(self, name: &str, address: &str) -> Result<Url, Error> {
        let refused = |why: &str| Error::Invalid(format!("{name} {why}: {}", shown(address)));
        let url = Url::parse(address)
            .ok()
            .ok_or_else(|| refused("is not an address"))?;
        if !url.username().is_empty() || url.password().is_some() {
            return Err(refused("contains a user name"));
        }
        let plain_is_fine = self == Self::ThisMachine && is_this_machine(&url);
        match url.scheme() {
            "https" => {}
            "http" if plain_is_fine => {}
            _ => return Err(refused("is not an https address")),
        }
        if url.fragment().is_some() {
            return Err(refused("has a fragment"));
        }
        Ok(url)
    }
}

/// An address of the provider for an error text. One that may hold a password, or that nobody can
/// take apart to see whether it does, is not repeated.
pub(crate) fn shown(address: &str) -> String {
    if address.contains('@') || Url::parse(address).is_err() {
        return "(not shown, it may contain a password)".to_owned();
    }
    quote(address)
}

fn is_this_machine(url: &Url) -> bool {
    Place::of_url(url) == Some(Place::ThisMachine)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALWAYS: [&str; 4] = [
        "https://auth.example.test/token",
        "https://auth.example.test:9443/token?tenant=1",
        "https://192.168.1.5/token",
        "https://127.0.0.1/token",
    ];
    const LOCAL: [&str; 5] = [
        "http://127.0.0.1:9000/token",
        "http://127.9.9.9/token",
        "http://localhost/token",
        "http://[::1]:9000/token",
        // The same machine as `127.0.0.1`, written as an address of IPv6: the system connects to that one.
        "http://[::ffff:127.0.0.1]/token",
    ];
    const NEVER: [&str; 15] = [
        "http://auth.example.test/token",
        "http://192.168.1.5/token",
        "http://169.254.169.254/latest/meta-data",
        "http://0.0.0.0/token",
        "http://[::ffff:192.168.1.5]/token",
        "http://[::ffff:169.254.169.254]/token",
        "http://localhost.evil.test/token",
        "http://127.0.0.1.evil.test/token",
        "http://127.0.0.1@evil.test/token",
        "file:///etc/passwd",
        "javascript:alert(1)",
        "ftp://127.0.0.1/token",
        "/token",
        "https://ana:hunter2@auth.example.test/token",
        "https://auth.example.test/token#x",
    ];

    #[test]
    fn a_provider_on_the_network_is_only_reached_over_https() {
        for address in ALWAYS {
            assert!(Reach::Network.allow("it", address).is_ok(), "{address}");
        }
        for address in LOCAL.into_iter().chain(NEVER) {
            assert!(Reach::Network.allow("it", address).is_err(), "{address}");
        }
    }

    #[test]
    fn a_provider_on_this_machine_may_name_plain_addresses_on_it() {
        for address in ALWAYS.into_iter().chain(LOCAL) {
            assert!(Reach::ThisMachine.allow("it", address).is_ok(), "{address}");
        }
        for address in NEVER {
            assert!(
                Reach::ThisMachine.allow("it", address).is_err(),
                "{address}"
            );
        }
    }

    #[test]
    fn a_password_in_an_address_is_not_repeated() {
        for address in [
            "https://ana:hunter2@auth.example.test/",
            "http://ana:hunter2@auth.example.test/",
            "ftp://ana:hunter2@auth.example.test/",
            "https://ana:hunter2@auth.example.test/#x",
            "https://ana:hunter2@",
            "https://ana:hunter2@[auth/",
            "https://auth.example.test:hunter2/",
            "ana:hunter2@auth.example.test",
            "//ana:hunter2@auth.example.test",
            "hunter2",
        ] {
            for reach in [Reach::Network, Reach::ThisMachine] {
                let error = reach.allow("it", address).unwrap_err().to_string();
                assert!(!error.contains("hunter2"), "{address}: {error}");
            }
        }
        let error = Reach::Network.allow("it", NEVER[0]).unwrap_err();
        assert!(error.to_string().contains(NEVER[0]), "others help: {error}");
    }

    #[test]
    fn the_issuer_decides_the_reach() {
        for local in LOCAL {
            let url = Url::parse(local).unwrap();
            assert_eq!(Reach::of_issuer(&url), Reach::ThisMachine, "{local}");
        }
        let url = Url::parse("https://auth.example.test/").unwrap();
        assert_eq!(Reach::of_issuer(&url), Reach::Network);
    }
}
