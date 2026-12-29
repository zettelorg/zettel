//! The connection to a provider: straight to it, and only where a provider may be.
//!
//! The door for providers of `zettel-reach` has read the address ([`Address`]) and judged a number in it. For a
//! number the client is given nothing: it connects to the number of the request, and [`Network`] sends no request
//! that is for another address than the one that was read. A name is looked up here, each time somebody connects,
//! and every address that it turns out to have is shown to that door: the client is given what came back as an
//! `AtProvider`, and nothing else. So a name that leads elsewhere the next time is looked at the next time as well,
//! and an answer that sends on to another address is not followed.

use std::error::Error;
use std::future::Future;
use std::io;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::{Request, RequestBuilder, Response, redirect, retry};
use zettel_reach::{AtProvider, Provider, Shut};

use crate::address::Address;
use crate::{Broken, Trouble};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// What a lookup comes to.
type Found<'a> = Pin<Box<dyn Future<Output = io::Result<Vec<IpAddr>>> + Send + 'a>>;

/// Who is asked for the addresses of a name. It decides nothing. A test has one that says what the test wants.
pub(crate) trait Names: Send + Sync {
    /// All addresses of a name.
    fn look_up<'a>(&'a self, name: &'a str) -> Found<'a>;
}

/// The lookup of this machine.
struct System;

impl Names for System {
    fn look_up<'a>(&'a self, name: &'a str) -> Found<'a> {
        Box::pin(async move {
            let found = tokio::net::lookup_host((name, 0)).await?;
            Ok(found.map(|address| address.ip()).collect())
        })
    }
}

/// The name leads to where no provider may be, or out of the network that it seems to be in.
#[derive(Debug, thiserror::Error)]
#[error("this name leads to an address that is not allowed")]
struct NotAllowed(Shut);

/// Looks a name up once for each connection, and gives the client what the door let through of that one answer.
struct Lookup {
    door: Provider,
    names: Arc<dyn Names>,
}

impl Resolve for Lookup {
    fn resolve(&self, name: Name) -> Resolving {
        let (door, names) = (self.door.clone(), Arc::clone(&self.names));
        Box::pin(async move {
            let found = names.look_up(name.as_str()).await?;
            let open = door.admit(&found).map_err(NotAllowed)?;
            Ok(Box::new(open.into_iter().map(AtProvider::address)) as Addrs)
        })
    }
}

/// Why a request did not go.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Unsent {
    /// It was for another scheme, name or port than those of the address that the door has read. Nothing was
    /// connected to.
    #[error("the request is for another address than the one of the provider")]
    Elsewhere,
    #[error("the provider was not reached")]
    Failed(#[source] reqwest::Error),
}

impl Unsent {
    pub(crate) fn why(&self) -> Trouble {
        match self {
            // Only an answer that sends on makes somebody ask elsewhere, and no provider answers like that.
            Self::Elsewhere => Trouble::BadAnswer,
            Self::Failed(error) => why(error),
        }
    }
}

/// The way to one provider.
#[derive(Debug, Clone)]
pub(crate) struct Network {
    client: reqwest::Client,
    address: Address,
}

impl Network {
    pub(crate) fn new(address: &Address) -> Result<Self, Broken> {
        Self::with(address, Arc::new(System))
    }

    fn with(address: &Address, names: Arc<dyn Names>) -> Result<Self, Broken> {
        zettel_tls::use_ring();
        let door = address.door().clone();
        let client = reqwest::Client::builder()
            .user_agent("zettel")
            .connect_timeout(CONNECT_TIMEOUT)
            // A proxy would look names up by itself, and read what is not encrypted.
            .no_proxy()
            .dns_resolver(Arc::new(Lookup { door, names }))
            // The key and the text would go along to wherever the first address says.
            .redirect(redirect::Policy::none())
            // Whoever asks knows what a second time costs.
            .retry(retry::never())
            // Somebody else may be at that address in a while, so the door looks at every connection.
            .pool_max_idle_per_host(0)
            // A few bytes could become very many.
            .no_gzip()
            .no_brotli();
        let client = client.build();
        Ok(Self {
            client: client.map_err(|_error| Trouble::NotReached)?,
            address: address.clone(),
        })
    }

    /// Asks for `path` below the address of the provider.
    pub(crate) fn get(&self, path: &str) -> RequestBuilder {
        self.client.get(self.address.below(path))
    }

    /// Sends to `path` below the address of the provider.
    pub(crate) fn post(&self, path: &str) -> RequestBuilder {
        self.client.post(self.address.below(path))
    }

    /// Sends a request that somebody else has written, if it is for this provider: the door has read one scheme,
    /// one name or number and one port, and has judged nothing else.
    pub(crate) async fn execute(&self, request: Request) -> Result<Response, Unsent> {
        if request.url().origin() != self.address.url().origin() {
            return Err(Unsent::Elsewhere);
        }
        self.client.execute(request).await.map_err(Unsent::Failed)
    }
}

/// Why nothing came back. Not what the error says: that has the address in it.
pub(crate) fn why(error: &(dyn Error + 'static)) -> Trouble {
    let mut next = Some(error);
    while let Some(error) = next {
        match error.downcast_ref::<NotAllowed>() {
            Some(NotAllowed(Shut::NobodyThere)) => return Trouble::AddressNotAllowed,
            Some(NotAllowed(Shut::LeadsElsewhere)) => return Trouble::LeadsOutside,
            None => next = error.source(),
        }
    }
    Trouble::NotReached
}

#[cfg(test)]
#[path = "network_tests.rs"]
mod tests;
