//! An internet for tests: names lead to addresses, and addresses to servers on a free port of 127.0.0.1.
//!
//! It answers whatever it is asked for, private addresses included, and writes down what that was. So a test sees
//! what the client under test has kept away from, and not what somebody else has.

use std::collections::{BTreeMap, VecDeque};
use std::io::{Error, ErrorKind, Result};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::future::BoxFuture;
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ClientConfig, RootCertStore, ServerConfig};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;
use tokio_rustls::TlsAcceptor;
use zettel_fetch::{Network, Reachable};

/// What a site sends back.
#[derive(Debug, Clone)]
pub enum Reply {
    /// These bytes, and then the connection is closed.
    Bytes(Vec<u8>),
    /// The first, and then the second again and again for as long as anybody reads, with a pause before each.
    Endless(Vec<u8>, Vec<u8>, Duration),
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

#[derive(Default)]
struct State {
    /// What each name leads to, one answer after the other. The last one stays.
    names: BTreeMap<String, VecDeque<Vec<IpAddr>>>,
    /// Where the server for an address really is.
    servers: BTreeMap<SocketAddr, SocketAddr>,
    own: Option<IpAddr>,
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
        self.state().own = Some(own);
    }

    /// Has `name` lead to each of these in turn, one for each time that somebody asks. The last one stays.
    pub fn name(&self, name: &str, answers: &[&[IpAddr]]) {
        let answers = answers.iter().map(|addresses| addresses.to_vec());
        self.state()
            .names
            .insert(name.to_owned(), answers.collect());
    }

    /// Puts a server at an address. `reply` gets the path that is asked for.
    ///
    /// # Errors
    ///
    /// Fails if there is no free port.
    pub async fn site(
        &self,
        at: SocketAddr,
        reply: impl Fn(&str) -> Reply + Send + Sync + 'static,
    ) -> Result<()> {
        self.serve(at, None, Arc::new(reply)).await
    }

    /// The same with TLS, and a certificate for `name` that only [`Internet::trust`] knows.
    ///
    /// # Errors
    ///
    /// Fails if there is no free port, or no certificate can be made.
    pub async fn tls_site(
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
        self.serve(at, Some(acceptor), Arc::new(reply)).await
    }

    async fn serve(&self, at: SocketAddr, tls: Option<TlsAcceptor>, reply: Site) -> Result<()> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let internet = self.clone();
        let mut state = self.state();
        state.servers.insert(at, address);
        state.tasks.spawn(async move {
            let mut open = JoinSet::new();
            while let Ok((stream, _)) = listener.accept().await {
                let (internet, tls) = (internet.clone(), tls.clone());
                let reply = Arc::clone(&reply);
                open.spawn(async move {
                    // Whoever breaks off is no failure of the server.
                    let _ = match tls {
                        None => internet.answer(stream, &reply).await,
                        Some(tls) => match tls.accept(stream).await {
                            Ok(stream) => internet.answer(stream, &reply).await,
                            Err(error) => Err(error),
                        },
                    };
                });
            }
        });
        Ok(())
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
        let answers = state.names.get_mut(name.strip_suffix('.').unwrap_or(name));
        let answer = answers.and_then(|answers| match answers.len() {
            0 | 1 => answers.front().cloned(),
            _several => answers.pop_front(),
        });
        drop(state);
        let answer = answer.ok_or_else(|| Error::new(ErrorKind::NotFound, "no such name"));
        Box::pin(async move { answer })
    }

    fn connect(&self, to: Reachable) -> BoxFuture<'_, Result<TcpStream>> {
        let to = to.address();
        let mut state = self.state();
        state.connected.push(to);
        let server = state.servers.get(&to).copied();
        drop(state);
        Box::pin(
            async move { TcpStream::connect(server.ok_or(ErrorKind::ConnectionRefused)?).await },
        )
    }

    fn own_address(&self, _to: SocketAddr) -> Option<IpAddr> {
        self.state().own
    }
}
