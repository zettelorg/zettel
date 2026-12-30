//! An internet for tests: names lead to addresses, and addresses to servers that are tasks of the test.
//!
//! It answers whatever it is asked for, private addresses included, and writes down what that was. So a test sees
//! what the client under test has kept away from, and not what somebody else has.
//!
//! A connection is a pipe in memory, so no test waits for the network of the machine, and one with a clock that
//! stands still sees exactly the time that the client under test takes.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{Error, ErrorKind, Result};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::future::BoxFuture;
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ClientConfig, RootCertStore, ServerConfig};
use tokio::io::{
    AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _, DuplexStream, duplex,
};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio_rustls::TlsAcceptor;
use zettel_fetch::{Connection, Network, Own, Reachable};

/// How much a pipe holds before whoever writes has to wait for the other side.
const PIPE_BYTES: usize = 64 * 1024;

/// How large a chunk of [`Reply::chunked`] is.
const CHUNK_BYTES: usize = 10_000;

/// What a site sends back.
#[derive(Debug, Clone)]
pub enum Reply {
    /// These bytes, and then the connection is closed.
    Bytes(Vec<u8>),
    /// The first, and then the second again and again for as long as anybody reads, with a pause before each.
    Endless(Vec<u8>, Vec<u8>, Duration),
    /// The first, and the second once there is a permit for it, which it takes.
    Held(Vec<u8>, Arc<Semaphore>, Vec<u8>),
    /// These bytes, and then the server is gone without a word: a connection with TLS does not end as it should.
    BreaksOff(Vec<u8>),
    /// Nothing, and the connection stays open.
    Silence,
}

impl Reply {
    /// An answer with a type and a body.
    #[must_use]
    pub fn ok(kind: &str, body: impl AsRef<[u8]>) -> Self {
        let body = body.as_ref();
        let length = body.len();
        let head =
            format!("HTTP/1.1 200 OK\r\ncontent-type: {kind}\r\ncontent-length: {length}\r\n\r\n");
        Self::Bytes([head.as_bytes(), body].concat())
    }

    /// An answer that does not say how long it is, and does say where it ends. `headers` are whole lines.
    #[must_use]
    pub fn chunked(headers: &str, body: impl AsRef<[u8]>) -> Self {
        let body = body.as_ref();
        let mut bytes =
            format!("HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n{headers}\r\n").into_bytes();
        // A chunk without anything is the end.
        for chunk in body.chunks(CHUNK_BYTES).chain([&[][..]]) {
            bytes.extend(format!("{:x}\r\n", chunk.len()).into_bytes());
            bytes.extend(chunk);
            bytes.extend(b"\r\n");
        }
        Self::Bytes(bytes)
    }

    #[must_use]
    pub fn html(body: &str) -> Self {
        Self::ok("text/html; charset=utf-8", body)
    }

    /// Sends the client somewhere else.
    #[must_use]
    pub fn to(address: &str) -> Self {
        let answer =
            format!("HTTP/1.1 302 Found\r\nlocation: {address}\r\ncontent-length: 0\r\n\r\n");
        Self::Bytes(answer.into_bytes())
    }
}

type Site = Arc<dyn Fn(&str) -> Reply + Send + Sync>;

/// A server at an address.
#[derive(Clone)]
struct Server {
    tls: Option<TlsAcceptor>,
    reply: Site,
}

#[derive(Default)]
struct State {
    /// What each name leads to, one answer after the other. The last one stays.
    names: BTreeMap<String, VecDeque<Vec<IpAddr>>>,
    /// How long whoever asks for a name waits for the answer.
    slow: BTreeMap<String, Duration>,
    servers: BTreeMap<SocketAddr, Server>,
    /// Where nobody answers, not even to say that nothing listens.
    silent: BTreeSet<SocketAddr>,
    own: Option<Own>,
    looked_up: Vec<String>,
    connected: Vec<SocketAddr>,
    requests: Vec<String>,
    certificates: Vec<CertificateDer<'static>>,
    tasks: JoinSet<()>,
}

/// The internet of one test. Clones share it.
#[derive(Clone, Default)]
pub struct Internet(Arc<Mutex<State>>);

impl std::fmt::Debug for Internet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Internet")
    }
}

impl Internet {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The address that the client under test has itself.
    pub fn live_at(&self, own: IpAddr) {
        self.state().own = Some(Own::Address(own));
    }

    /// Has the machine of the client under test not know which address it would connect from.
    pub fn live_nowhere_known(&self) {
        self.state().own = Some(Own::Unknown);
    }

    /// Has nobody answer at an address: whoever connects there waits for as long as they like.
    pub fn silence(&self, at: SocketAddr) {
        self.state().silent.insert(at);
    }

    /// Has `name` lead to each of these in turn, one for each time that somebody asks. The last one stays.
    pub fn name(&self, name: &str, answers: &[&[IpAddr]]) {
        let answers = answers.iter().map(|addresses| addresses.to_vec());
        self.state()
            .names
            .insert(name.to_owned(), answers.collect());
    }

    /// Has whoever asks for `name` wait this long for the answer, as if its own name servers were slow.
    pub fn slow_name(&self, name: &str, wait: Duration) {
        self.state().slow.insert(name.to_owned(), wait);
    }

    /// Puts a server at an address. `reply` gets the path that is asked for.
    pub fn site(&self, at: SocketAddr, reply: impl Fn(&str) -> Reply + Send + Sync + 'static) {
        self.serve(at, None, Arc::new(reply));
    }

    /// The same with TLS, and a certificate for `name` that only [`Internet::trust`] knows.
    ///
    /// # Errors
    ///
    /// Fails if no certificate can be made.
    pub fn tls_site(
        &self,
        at: SocketAddr,
        name: &str,
        reply: impl Fn(&str) -> Reply + Send + Sync + 'static,
    ) -> Result<()> {
        let made = rcgen::generate_simple_self_signed([name.to_owned()]).map_err(Error::other)?;
        let certificate = made.cert.der().clone();
        let key =
            PrivateKeyDer::try_from(made.signing_key.serialize_der()).map_err(Error::other)?;
        let config = ServerConfig::builder_with_provider(provider()?);
        let config = config
            .with_safe_default_protocol_versions()
            .map_err(Error::other)?;
        let config = config.with_no_client_auth();
        let config = config.with_single_cert(vec![certificate.clone()], key);
        self.state().certificates.push(certificate);
        let acceptor = TlsAcceptor::from(Arc::new(config.map_err(Error::other)?));
        self.serve(at, Some(acceptor), Arc::new(reply));
        Ok(())
    }

    fn serve(&self, at: SocketAddr, tls: Option<TlsAcceptor>, reply: Site) {
        self.state().servers.insert(at, Server { tls, reply });
    }

    /// The other end of a connection to `server`, which a task of this internet answers on.
    fn open(&self, server: Server) -> DuplexStream {
        let (ours, theirs) = duplex(PIPE_BYTES);
        let internet = self.clone();
        self.state().tasks.spawn(async move {
            // Whoever breaks off is no failure of the server.
            let _ = match server.tls {
                None => internet.answer(theirs, &server.reply).await,
                Some(tls) => match tls.accept(theirs).await {
                    Ok(stream) => internet.answer(stream, &server.reply).await,
                    Err(error) => Err(error),
                },
            };
        });
        ours
    }

    async fn answer<S>(&self, mut stream: S, reply: &Site) -> Result<()>
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            if stream.read_buf(&mut request).await? == 0 {
                return Ok(());
            }
        }
        let request = String::from_utf8_lossy(&request).into_owned();
        let path = request.split(' ').nth(1).unwrap_or_default().to_owned();
        self.state().requests.push(request);
        match reply(&path) {
            Reply::Bytes(bytes) => {
                stream.write_all(&bytes).await?;
                stream.shutdown().await
            }
            Reply::Endless(first, then, pause) => {
                stream.write_all(&first).await?;
                loop {
                    tokio::time::sleep(pause).await;
                    stream.write_all(&then).await?;
                    stream.flush().await?;
                }
            }
            Reply::Held(first, permits, then) => {
                stream.write_all(&first).await?;
                stream.flush().await?;
                permits.acquire().await.map_err(Error::other)?.forget();
                stream.write_all(&then).await?;
                stream.shutdown().await
            }
            Reply::BreaksOff(bytes) => {
                stream.write_all(&bytes).await?;
                stream.flush().await
            }
            Reply::Silence => std::future::pending().await,
        }
    }

    /// A client that knows the certificates of all sites here, and no others.
    ///
    /// # Errors
    ///
    /// Fails if one of them is no certificate.
    pub fn trust(&self) -> Result<ClientConfig> {
        let mut roots = RootCertStore::empty();
        for certificate in &self.state().certificates {
            roots.add(certificate.clone()).map_err(Error::other)?;
        }
        let config = ClientConfig::builder_with_provider(provider()?);
        let config = config
            .with_safe_default_protocol_versions()
            .map_err(Error::other)?;
        let config = config.with_root_certificates(roots);
        Ok(config.with_no_client_auth())
    }

    /// The names that were asked for, in the order in which they were.
    #[must_use]
    pub fn looked_up(&self) -> Vec<String> {
        self.state().looked_up.clone()
    }

    /// The addresses that somebody has tried to connect to, whether or not there is a server.
    #[must_use]
    pub fn connected(&self) -> Vec<SocketAddr> {
        self.state().connected.clone()
    }

    /// The heads of all requests that came.
    #[must_use]
    pub fn requests(&self) -> Vec<String> {
        self.state().requests.clone()
    }
}

fn provider() -> Result<Arc<CryptoProvider>> {
    zettel_tls::use_ring();
    let provider = CryptoProvider::get_default().map(Arc::clone);
    provider.ok_or_else(|| Error::other("this process has no TLS"))
}

impl Network for Internet {
    fn look_up<'a>(&'a self, name: &'a str) -> BoxFuture<'a, Result<Vec<IpAddr>>> {
        let mut state = self.state();
        state.looked_up.push(name.to_owned());
        let name = name.strip_suffix('.').unwrap_or(name);
        let wait = state.slow.get(name).copied();
        let answers = state.names.get_mut(name);
        let answer = answers.and_then(|answers| match answers.len() {
            0 | 1 => answers.front().cloned(),
            _several => answers.pop_front(),
        });
        drop(state);
        let answer = answer.ok_or_else(|| Error::new(ErrorKind::NotFound, "no such name"));
        Box::pin(async move {
            if let Some(wait) = wait {
                tokio::time::sleep(wait).await;
            }
            answer
        })
    }

    fn connect(&self, to: Reachable) -> BoxFuture<'_, Result<Connection>> {
        let to = to.address();
        let mut state = self.state();
        state.connected.push(to);
        let server = state.servers.get(&to).cloned();
        let is_silent = state.silent.contains(&to);
        drop(state);
        if is_silent {
            return Box::pin(std::future::pending());
        }
        let line = server.map(|server| Box::new(self.open(server)) as Connection);
        Box::pin(async move { line.ok_or_else(|| ErrorKind::ConnectionRefused.into()) })
    }

    fn own_address(&self, _to: SocketAddr) -> Own {
        // A test that says nothing about it is about something else: there is no way that would be its own.
        self.state().own.unwrap_or(Own::NoWay)
    }
}
