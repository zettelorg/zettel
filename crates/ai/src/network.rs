//! The connection to a provider: straight to it, and only where a provider may be.
//!
//! [`Address`] looks at a number that somebody has entered. A name is looked up here, and what it turns out to be is
//! what is connected to, so a name that leads elsewhere the next time is looked at the next time as well.

use std::error::Error;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::{RequestBuilder, Response, redirect, retry};
use url::Url;

use crate::address::{Address, Place, is_never_a_provider, is_private};
use crate::{Broken, Trouble};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// The name leads to where no provider may be, or out of the network that it seems to be in.
#[derive(Debug, thiserror::Error)]
#[error("this name leads to an address that is not allowed")]
struct NotAllowed;

struct Lookup {
    place: Place,
}

impl Resolve for Lookup {
    fn resolve(&self, name: Name) -> Resolving {
        let place = self.place;
        Box::pin(async move {
            let found = tokio::net::lookup_host((name.as_str(), 0)).await?;
            let found: Vec<SocketAddr> = found.collect();
            // One that is not allowed spoils all: whoever answers decides which is taken.
            if !found.iter().all(|address| is_allowed(*address, place)) {
                return Err(NotAllowed.into());
            }
            Ok(Box::new(found.into_iter()) as Addrs)
        })
    }
}

/// People were told that a [`Place::OwnNetwork`] is one, and `http://` is only for there.
fn is_allowed(address: SocketAddr, place: Place) -> bool {
    let ip = address.ip();
    !is_never_a_provider(ip)
        && match place {
            Place::OwnNetwork => is_private(ip),
            Place::Outside => true,
        }
}

/// The way to one provider.
#[derive(Debug, Clone)]
pub(crate) struct Network(reqwest::Client);

impl Network {
    pub(crate) fn new(address: &Address) -> Result<Self, Broken> {
        zettel_tls::use_ring();
        let place = address.place();
        let client = reqwest::Client::builder()
            .user_agent("zettel")
            .connect_timeout(CONNECT_TIMEOUT)
            // A proxy would look names up by itself, and read what is not encrypted.
            .no_proxy()
            .dns_resolver(Arc::new(Lookup { place }))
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
    fn a_name_has_to_lead_to_where_it_seems_to() {
        let at = |ip: &str| SocketAddr::new(ip.parse().unwrap(), 0);
        for (ip, own, outside) in [
            ("127.0.0.1", true, true),
            ("192.168.1.5", true, true),
            ("93.184.216.34", false, true),
            ("2606:2800:220:1::1", false, true),
            ("169.254.169.254", false, false),
            ("::ffff:169.254.169.254", false, false),
            ("0.0.0.0", false, false),
        ] {
            assert_eq!(is_allowed(at(ip), Place::OwnNetwork), own, "{ip}");
            assert_eq!(is_allowed(at(ip), Place::Outside), outside, "{ip}");
        }
    }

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

    /// `localhost` is a name, so this goes through the lookup.
    #[tokio::test]
    async fn a_name_is_looked_up_here() {
        let lookup = |place| Lookup { place }.resolve("localhost".parse().unwrap());
        assert!(lookup(Place::OwnNetwork).await.unwrap().count() > 0);
        assert!(lookup(Place::Outside).await.is_ok());
    }
}
