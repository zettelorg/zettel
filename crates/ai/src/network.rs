//! The connection to a provider: straight to it, and only where a provider may be.
//!
//! The door for providers of `zettel-reach` has read the address ([`Address`]) and judged a number in it. A name is
//! looked up here, each time somebody connects, and every address that it turns out to have is shown to that door:
//! the client is given what came back as a `Reachable`, and nothing else. So a name that leads elsewhere the next
//! time is looked at the next time as well, and an answer that sends on to another address is not followed.

use std::error::Error;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::{RequestBuilder, Response, redirect, retry};
use url::Url;
use zettel_reach::{Provider, Reachable};

use crate::address::{Address, Place};
use crate::{Broken, Trouble};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// The name leads to where no provider may be, or out of the network that it seems to be in.
#[derive(Debug, thiserror::Error)]
#[error("this name leads to an address that is not allowed")]
struct NotAllowed;

struct Lookup {
    door: Provider,
}

impl Resolve for Lookup {
    fn resolve(&self, name: Name) -> Resolving {
        let door = self.door.clone();
        Box::pin(async move {
            let found = tokio::net::lookup_host((name.as_str(), 0)).await?;
            let found: Vec<IpAddr> = found.map(|address| address.ip()).collect();
            let open = door.admit(&found).map_err(|_refused| NotAllowed)?;
            Ok(Box::new(open.into_iter().map(Reachable::address)) as Addrs)
        })
    }
}

/// The way to one provider.
#[derive(Debug, Clone)]
pub(crate) struct Network(reqwest::Client);

impl Network {
    pub(crate) fn new(address: &Address) -> Result<Self, Broken> {
        zettel_tls::use_ring();
        let (place, door) = (address.place(), address.door().clone());
        let client = reqwest::Client::builder()
            .user_agent("zettel")
            .connect_timeout(CONNECT_TIMEOUT)
            // A proxy would look names up by itself, and read what is not encrypted.
            .no_proxy()
            .dns_resolver(Arc::new(Lookup { door }))
            // The key and the text would go along to wherever the first address says.
            .redirect(redirect::Policy::none())
            // Whoever asks knows what a second time costs.
            .retry(retry::never())
            .https_only(place == Place::Outside)
            // Somebody else may be at that address in a while.
            .pool_max_idle_per_host(0)
            // A few bytes could become very many.
            .no_gzip()
            .no_brotli();
        let client = client.build();
        Ok(Self(client.map_err(|_error| Trouble::NotReached)?))
    }

    pub(crate) fn get(&self, url: Url) -> RequestBuilder {
        self.0.get(url)
    }

    pub(crate) fn post(&self, url: Url) -> RequestBuilder {
        self.0.post(url)
    }

    pub(crate) async fn execute(&self, request: reqwest::Request) -> reqwest::Result<Response> {
        self.0.execute(request).await
    }
}

/// Why nothing came back. Not what the error says: that has the address in it.
pub(crate) fn why(error: &(dyn Error + 'static)) -> Trouble {
    let mut next = Some(error);
    while let Some(error) = next {
        if error.is::<NotAllowed>() {
            return Trouble::AddressNotAllowed;
        }
        next = error.source();
    }
    Trouble::NotReached
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_address_is_found_below_other_errors() {
        #[derive(Debug, thiserror::Error)]
        #[error("around it")]
        struct Around(#[source] Box<dyn Error + Send + Sync>);

        let refused = Around(Box::new(Around(NotAllowed.into())));
        assert_eq!(why(&refused), Trouble::AddressNotAllowed);
        let gone = Around("nobody is there".into());
        assert_eq!(why(&gone), Trouble::NotReached);
    }

    fn lookup(address: &str, name: &str) -> Resolving {
        let door = Address::parse(address).unwrap().door().clone();
        Lookup { door }.resolve(name.parse().unwrap())
    }

    /// `localhost` is a name, so this goes through the lookup, and what comes back has the port that was entered.
    #[tokio::test]
    async fn a_name_is_looked_up_here_and_shown_to_the_door() {
        let found: Vec<_> = lookup("http://localhost:11434/v1", "localhost")
            .await
            .unwrap()
            .collect();
        assert!(!found.is_empty());
        for address in found {
            assert!(address.ip().is_loopback(), "{address}");
            assert_eq!(address.port(), 11434);
        }
        // A name of the internet may lead to this machine: its certificate says who answers.
        let outside = lookup("https://llm.example.org/v1", "localhost").await;
        assert!(outside.unwrap().count() > 0);
    }

    /// The system knows this name and says a public address for it, without asking anybody. A name that was entered
    /// as one of the own network does not lead there.
    #[tokio::test]
    async fn a_name_of_the_own_network_that_leads_outside_is_refused() {
        let refused = lookup("http://ollama.lan:11434/v1", "93.184.216.34").await;
        let refused = refused.err().expect("a public address");
        assert_eq!(why(refused.as_ref()), Trouble::AddressNotAllowed);
        let refused = lookup("https://llm.example.org/v1", "169.254.169.254").await;
        let refused = refused.err().expect("where clouds give out credentials");
        assert_eq!(why(refused.as_ref()), Trouble::AddressNotAllowed);
    }
}
