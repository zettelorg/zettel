//! From an address to what is there, one redirect after the other.

use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use bytes::Bytes;
use hyper::header;
use hyper_util::rt::TokioIo;
use rustls::ClientConfig;
use rustls::pki_types::ServerName;
use tokio::net::TcpStream;
use tokio::time::timeout;
use tracing::instrument::WithSubscriber as _;
use tracing::subscriber::NoSubscriber;
use url::{Host, Url};
use zettel_reach::{Rules, Scheme, Target, Trail, Whereabouts};

use crate::exchange::{Answer, Wish, ask, text};
use crate::head::ends_here;
use crate::network::System;
use crate::tls::Tls;
use crate::{Failure, Network, Page};

/// For a page, with all that it is sent on to.
const PAGE_TIME: Duration = Duration::from_secs(10);
/// The same for a picture.
const PICTURE_TIME: Duration = Duration::from_secs(8);
/// For the addresses of a name, and to connect to one of them.
const STEP_TIME: Duration = Duration::from_secs(4);

/// How many addresses of a name are tried.
const ADDRESSES: usize = 3;
/// How often a request is sent on.
const REDIRECTS: usize = 5;

/// Some sites have hundreds of kilobytes of scripts before their title.
const PAGE_BYTES: usize = 2 * 1024 * 1024;
const PICTURE_BYTES: usize = 3 * 1024 * 1024;

const PAGE: Wish = Wish {
    accept: "text/html,application/xhtml+xml",
    most: PAGE_BYTES,
    is_enough: ends_here,
};

const PICTURE: Wish = Wish {
    accept: "image/avif,image/webp,image/png,image/jpeg,image/gif",
    most: PICTURE_BYTES,
    is_enough: |_, _| false,
};

/// Counts the bytes that came, also when nothing came of them.
#[derive(Debug, Default)]
pub struct Meter(AtomicU64);

impl Meter {
    pub(crate) fn add(&self, bytes: usize) {
        self.0.fetch_add(bytes as u64, Ordering::Relaxed);
    }

    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

/// What came for a picture. Whether it is one, only its bytes can say.
pub type PictureBytes = Bytes;

/// Clones share everything.
#[derive(Debug, Clone)]
pub struct Fetcher {
    rules: Arc<Rules>,
    network: Arc<dyn Network>,
    tls: Tls,
}

impl Fetcher {
    #[must_use]
    pub fn new(rules: Rules) -> Self {
        Self::with_network(rules, Arc::new(System))
    }

    /// The same in another network, for tests.
    #[must_use]
    pub fn with_network(rules: Rules, network: Arc<dyn Network>) -> Self {
        Self {
            rules: Arc::new(rules),
            network,
            tls: Tls::default(),
        }
    }

    /// The same that trusts nobody but whom `config` does, for tests.
    #[must_use]
    pub fn trusting(self, config: ClientConfig) -> Self {
        Self {
            tls: Tls::with(config),
            ..self
        }
    }

    /// The page at `address`, as far as its head goes.
    ///
    /// # Errors
    ///
    /// See [`Failure`].
    pub async fn page(&self, address: &str, meter: &Meter) -> Result<Page, Failure> {
        let url = Url::parse(address).ok().ok_or(Failure::Unsuitable)?;
        let (url, headers, body) = self.follow(url, PAGE, PAGE_TIME, meter).await?;
        let kind = text(&headers, &header::CONTENT_TYPE).unwrap_or("text/html");
        Page::new(url, kind, body).ok_or(Failure::NotThere)
    }

    /// What is at an address that a page has named as its picture.
    ///
    /// # Errors
    ///
    /// See [`Failure`].
    pub async fn picture(&self, url: Url, meter: &Meter) -> Result<PictureBytes, Failure> {
        let (_, _, body) = self.follow(url, PICTURE, PICTURE_TIME, meter).await?;
        Ok(body.into())
    }

    async fn follow(
        &self,
        first: Url,
        wish: Wish,
        limit: Duration,
        meter: &Meter,
    ) -> Result<(Url, header::HeaderMap, Vec<u8>), Failure> {
        let all = async {
            let (mut url, mut trail) = (first, Trail::default());
            for _ in 0..=REDIRECTS {
                // Each address anew, the one of a redirect like the first.
                let target = Target::read(&url)?;
                let answer = self.ask(&url, &target, trail, (wish, meter)).await?;
                trail = trail.after(&target);
                match answer {
                    Answer::Found { headers, body } => return Ok((url, headers, body)),
                    Answer::Elsewhere(next) => url = next,
                }
            }
            Err(Failure::TooManyRedirects)
        };
        let done = timeout(limit, all).await;
        done.map_err(|_elapsed| Failure::TooSlow)?
    }

    async fn ask(
        &self,
        url: &Url,
        target: &Target,
        trail: Trail,
        (wish, meter): (Wish, &Meter),
    ) -> Result<Answer, Failure> {
        // First, because it is the one thing here that an admin has to read about.
        let tls = match target.scheme() {
            Scheme::Https => Some(self.tls.connector().await?),
            Scheme::Http => None,
        };
        let asking = async {
            let stream = self.connect(target, trail).await?;
            let Some(tls) = tls else {
                return ask(TokioIo::new(stream), url, wish, meter).await;
            };
            let stream = tls.connect(server_name(target)?, stream).await;
            let stream = stream.map_err(|_untrusted| Failure::NotReached)?;
            ask(TokioIo::new(stream), url, wish, meter).await
        };
        // The libraries would write the address into the log.
        asking.with_subscriber(NoSubscriber::default()).await
    }

    /// Finds out where the target is, shows every address of it to the rules, and connects to one of those that
    /// they give back.
    async fn connect(&self, target: &Target, trail: Trail) -> Result<TcpStream, Failure> {
        let found = self.addresses(target).await?;
        let own = |to| self.network.own_address(to);
        let open = self.rules.admit(target, trail, &found, &own)?;
        for to in open.into_iter().take(ADDRESSES) {
            let connecting = self.network.connect(to);
            if let Ok(Ok(stream)) = timeout(STEP_TIME, connecting).await {
                return Ok(stream);
            }
        }
        Err(Failure::NotReached)
    }

    async fn addresses(&self, target: &Target) -> Result<Vec<IpAddr>, Failure> {
        let name = match self.rules.find(target)? {
            Whereabouts::Known(ip) => return Ok(vec![ip]),
            Whereabouts::Ask(name) => name,
        };
        let found = timeout(STEP_TIME, self.network.look_up(&name)).await;
        match found {
            Ok(Ok(found)) => Ok(found),
            Ok(Err(_)) | Err(_) => Err(Failure::NotReached),
        }
    }
}

/// The name that the certificate has to be for.
fn server_name(target: &Target) -> Result<ServerName<'static>, Failure> {
    let name = match target.host() {
        Host::Domain(name) => {
            let name = name.strip_suffix('.').unwrap_or(name);
            ServerName::try_from(name.to_owned()).ok()
        }
        Host::Ipv4(ip) => Some(IpAddr::from(*ip).into()),
        Host::Ipv6(ip) => Some(IpAddr::from(*ip).into()),
    };
    name.ok_or(Failure::Unsuitable)
}
