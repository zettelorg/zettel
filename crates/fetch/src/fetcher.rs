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
use tokio::time::{Instant, sleep_until, timeout, timeout_at};
use tracing::instrument::WithSubscriber as _;
use tracing::subscriber::NoSubscriber;
use url::{Host, Url};
use zettel_reach::{Rules, Scheme, Target, Trail, Whereabouts};

use crate::download::{AnyFile, Download};
use crate::exchange::{Answer, Take, Whole, Wish, ask, text};
use crate::head::ends_here;
use crate::network::{Connection, System};
use crate::tls::Tls;
use crate::{Failure, Network, Page};

/// For a page, with all that it is sent on to.
const PAGE_TIME: Duration = Duration::from_secs(10);
/// The same for a picture.
const PICTURE_TIME: Duration = Duration::from_secs(8);
/// Until the answer with a file begins, with all that it is sent on to. How fast the file itself has to come is for
/// whoever takes it to say.
const FILE_TIME: Duration = Duration::from_secs(15);
/// For the addresses of a name and to connect to one of them, both together. Also the least that a step takes which
/// comes to nothing, whatever the reason: `Fetcher::step` waits for it.
pub const STEP_TIME: Duration = Duration::from_secs(4);

/// How many addresses of a name are tried.
const ADDRESSES: usize = 3;
/// How often a request is sent on.
const REDIRECTS: usize = 5;

/// Some sites have hundreds of kilobytes of scripts before their title.
const PAGE_BYTES: usize = 2 * 1024 * 1024;
const PICTURE_BYTES: usize = 3 * 1024 * 1024;

/// The head of a page.
fn page_wish(meter: &Meter) -> Wish<'_> {
    Wish {
        accept: "text/html,application/xhtml+xml",
        most: PAGE_BYTES,
        is_enough: ends_here,
        meter,
    }
}

fn picture_wish(meter: &Meter) -> Wish<'_> {
    Wish {
        accept: "image/avif,image/webp,image/png,image/jpeg,image/gif",
        most: PICTURE_BYTES,
        is_enough: |_, _| false,
        meter,
    }
}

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
    pub async fn page(&self, address: Url, meter: &Meter) -> Result<Page, Failure> {
        let wish = page_wish(meter);
        let (url, Whole { headers, body }) = self.follow(address, &wish, PAGE_TIME).await?;
        let kind = text(&headers, &header::CONTENT_TYPE).unwrap_or("text/html");
        Page::new(url, kind, body).ok_or(Failure::NotThere)
    }

    /// What is at an address that a page has named as its picture.
    ///
    /// # Errors
    ///
    /// See [`Failure`].
    pub async fn picture(&self, url: Url, meter: &Meter) -> Result<PictureBytes, Failure> {
        let wish = picture_wish(meter);
        let (_, Whole { body, .. }) = self.follow(url, &wish, PICTURE_TIME).await?;
        Ok(body.into())
    }

    /// The file at `address`, of any kind and size, as soon as its answer begins. Its bytes come while somebody asks for
    /// them.
    ///
    /// # Errors
    ///
    /// See [`Failure`].
    pub async fn file(&self, address: Url) -> Result<Download, Failure> {
        let (url, coming) = self.follow(address, &AnyFile, FILE_TIME).await?;
        Ok(Download::new(url, coming))
    }

    /// Goes from one address to the next until there is an answer, and does with that what `to` says.
    async fn follow<T: Take>(
        &self,
        first: Url,
        to: &T,
        limit: Duration,
    ) -> Result<(Url, T::Taken), Failure> {
        let all = async {
            let (mut url, mut trail) = (first, Trail::default());
            for _ in 0..=REDIRECTS {
                // Each address anew, the one of a redirect like the first.
                let (answer, after) = self.step(&url, trail, to).await?;
                trail = after;
                match answer {
                    Answer::Found(taken) => return Ok((url, taken)),
                    Answer::Elsewhere(next) => url = next,
                }
            }
            Err(Failure::TooManyRedirects)
        };
        let done = timeout(limit, all).await;
        done.map_err(|_elapsed| Failure::TooSlow)?
    }

    /// One address: from reading it to its answer, and what the way is like after it.
    ///
    /// **A step that gets no connection ends [`STEP_TIME`] after it began, not sooner and not later.** Every step of
    /// every fetch goes through here, and this is the one place that a failure of a step comes out of: it waits
    /// until then, and [`Fetcher::connect`] gives up then. So a name that leads into the network of the server, one
    /// that nobody has, one that is not asked about, an address that is refused, one where a machine says that
    /// nothing listens, and one where nobody answers at all end at the same moment, wherever the step stands: first,
    /// after a redirect, or as the picture of a page. How long it took to find out does not show.
    ///
    /// Once there is a connection, the time is that of whoever answers there: a site that says nothing after it
    /// took the connection shows that it is there.
    async fn step<T: Take>(
        &self,
        url: &Url,
        trail: Trail,
        to: &T,
    ) -> Result<(Answer<T::Taken>, Trail), Failure> {
        let began = Instant::now();
        let done = self.try_step(url, trail, to, began).await;
        if done.is_err() {
            sleep_until(began + STEP_TIME).await;
        }
        done
    }

    async fn try_step<T: Take>(
        &self,
        url: &Url,
        trail: Trail,
        to: &T,
        began: Instant,
    ) -> Result<(Answer<T::Taken>, Trail), Failure> {
        let target = Target::read(url)?;
        // Before what is kept from the log, because it is the one thing here that an admin has to read about.
        let tls = match target.scheme() {
            Scheme::Https => Some((self.tls.connector().await?, server_name(&target)?)),
            Scheme::Http => None,
        };
        let asking = async {
            let line = self.connect(&target, trail, began).await?;
            let Some((tls, name)) = tls else {
                return ask(TokioIo::new(line), url, to).await;
            };
            let line = tls.connect(name, line).await;
            let line = line.map_err(|_untrusted| Failure::NotTrusted)?;
            ask(TokioIo::new(line), url, to).await
        };
        // The libraries would write the address into the log.
        let answer = asking.with_subscriber(NoSubscriber::default()).await?;
        Ok((answer, trail.after(&target)))
    }

    /// Finds out where the target is, shows every address of it to the rules, and connects to one of those that
    /// they give back.
    ///
    /// All of that is over when the step is [`STEP_TIME`] old: the lookup and every address together. Each address
    /// gets an equal part of what is left, so one that never answers does not take the turn of the next.
    async fn connect(
        &self,
        target: &Target,
        trail: Trail,
        began: Instant,
    ) -> Result<Connection, Failure> {
        let found = self.addresses(target, began).await?;
        let own = |to| self.network.own_address(to);
        let open = self.rules.admit(target, trail, &found, &own)?;
        let open: Vec<_> = open.into_iter().take(ADDRESSES).collect();
        let end = began + STEP_TIME;
        let mut turns = u32::try_from(open.len()).unwrap_or(u32::MAX);
        for to in open {
            let left = end.saturating_duration_since(Instant::now());
            let turn = left.checked_div(turns).unwrap_or_default();
            turns = turns.saturating_sub(1);
            if let Ok(Ok(line)) = timeout(turn, self.network.connect(to)).await {
                return Ok(line);
            }
        }
        Err(Failure::NotReached)
    }

    async fn addresses(&self, target: &Target, began: Instant) -> Result<Vec<IpAddr>, Failure> {
        let name = match self.rules.find(target)? {
            Whereabouts::Known(ip) => return Ok(vec![ip]),
            Whereabouts::Ask(name) => name,
        };
        let found = timeout_at(began + STEP_TIME, self.network.look_up(&name)).await;
        match found {
            Ok(Ok(found)) if !found.is_empty() => Ok(found),
            Ok(Ok(_) | Err(_)) => Err(Failure::NoSuchName),
            Err(_elapsed) => Err(Failure::NotReached),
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
