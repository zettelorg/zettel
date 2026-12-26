//! Whom the client connects to, tried with real TLS servers and a real proxy.
//!
//! Which certificates count and which proxy is used comes from the environment, and a test cannot
//! change its own. Such a test runs itself again in a second process that has the right one.

use std::ffi::OsStr;
use std::io::{Read as _, Write};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;
use tokio::task::JoinSet;
use tokio::time::{advance, timeout};
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::ServerConfig;
use tokio_rustls::rustls::crypto::CryptoProvider;
use tokio_rustls::rustls::pki_types::PrivateKeyDer;

use super::*;
use crate::{Client, Registration, Settings};

const EVERYWHERE: [Reach; 2] = [Reach::Network, Reach::ThisMachine];

/// Set in the second process.
const AGAIN: &str = "ZETTEL_OIDC_TEST_AGAIN";

/// Runs `test` in a second process with these variables. `false` in that process.
fn run_again(test: &str, variables: &[(&str, &OsStr)]) -> bool {
    if std::env::var_os(AGAIN).is_some() {
        return false;
    }
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["--exact", &format!("http::connections::{test}")]);
    // This machine's own list of certificates must not help.
    command.env("SSL_CERT_DIR", "");
    command.env(AGAIN, "1").envs(variables.iter().copied());
    let output = command.output().unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{text}");
    assert!(text.contains("1 passed"), "it did not run: {text}");
    true
}

/// A path that nothing uses, and that is empty again afterwards, however the test ends.
struct ScratchFile(PathBuf);

impl ScratchFile {
    fn new(name: &str) -> Self {
        let name = format!("zettel-oidc-{}-{name}", std::process::id());
        Self(std::env::temp_dir().join(name))
    }
}

impl Drop for ScratchFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// An HTTPS server on 127.0.0.1 with a certificate of its own for `name`.
struct TlsServer {
    address: SocketAddr,
    certificate: String,
    requests: Arc<AtomicU32>,
    _tasks: JoinSet<()>,
}

impl TlsServer {
    async fn start(name: &str) -> Self {
        use_ring();
        let made = rcgen::generate_simple_self_signed([name.to_owned()]).unwrap();
        let key = PrivateKeyDer::try_from(made.signing_key.serialize_der()).unwrap();
        let provider = Arc::clone(CryptoProvider::get_default().unwrap());
        let config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![made.cert.der().clone()], key)
            .unwrap();
        let acceptor = TlsAcceptor::from(Arc::new(config));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let requests = Arc::new(AtomicU32::new(0));
        let count = Arc::clone(&requests);
        let mut tasks = JoinSet::new();
        tasks.spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let Ok(mut stream) = acceptor.accept(stream).await else {
                    continue;
                };
                if stream.read(&mut [0; 1024]).await.is_ok_and(|read| read > 0) {
                    count.fetch_add(1, Ordering::Relaxed);
                    let answer =
                        b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nhi";
                    let _ = stream.write_all(answer).await;
                }
            }
        });
        Self {
            address,
            certificate: made.cert.pem(),
            requests,
            _tasks: tasks,
        }
    }

    fn url(&self) -> Url {
        Url::parse(&format!("https://{}/", self.address)).unwrap()
    }

    fn requests(&self) -> u32 {
        self.requests.load(Ordering::Relaxed)
    }
}

fn client_of(issuer: &Url) -> Client {
    let settings = Settings::new(Registration {
        issuer: issuer.as_str(),
        client_id: "zettel",
        client_secret: "secret",
        scopes: "openid",
        redirect_uri: "https://notes.example.test/callback",
        other_audiences: &[],
    });
    Client::new(settings.unwrap())
}

/// The server is refused for its certificate, before it is told anything.
async fn assert_refused(server: &TlsServer, reason: &str) {
    for reach in EVERYWHERE {
        let http = Http::new(reach).unwrap();
        let error = fetch(http.get(&server.url())).await.unwrap_err();
        assert!(matches!(error, Error::Unavailable(_)), "{error}");
        assert!(error.to_string().contains(reason), "{reach:?}: {error}");
        assert_eq!(server.requests(), 0, "{reach:?}: a request arrived");
    }
}

#[tokio::test]
async fn a_certificate_nobody_vouches_for_is_refused() {
    let server = TlsServer::start("127.0.0.1").await;
    assert_refused(&server, "UnknownIssuer").await;

    let issuer = server.url();
    let error = client_of(&issuer).check().await.unwrap_err();
    assert!(error.to_string().contains("UnknownIssuer"), "{error}");
    assert_eq!(server.requests(), 0);
}

#[tokio::test]
async fn a_trusted_certificate_counts_only_for_its_own_name() {
    let file = ScratchFile::new("trusted.pem");
    let test = "a_trusted_certificate_counts_only_for_its_own_name";
    if run_again(test, &[("SSL_CERT_FILE", file.0.as_os_str())]) {
        return;
    }
    let file = PathBuf::from(std::env::var_os("SSL_CERT_FILE").unwrap());
    let right = TlsServer::start("127.0.0.1").await;
    let wrong = TlsServer::start("auth.example.test").await;
    let both = format!("{}{}", right.certificate, wrong.certificate);
    std::fs::write(&file, both).unwrap();

    assert_refused(&wrong, "not valid for name").await;
    for reach in EVERYWHERE {
        let http = Http::new(reach).unwrap();
        assert_eq!(fetch(http.get(&right.url())).await, Ok(b"hi".to_vec()));
    }
    assert_eq!(right.requests(), 2);
}

#[tokio::test]
async fn a_provider_on_the_network_is_never_asked_in_the_clear() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let http = Http::new(Reach::Network).unwrap();
    let request = http.get(&Url::parse(&url).unwrap());
    let outcome = timeout(Duration::from_secs(5), fetch(request)).await;
    assert!(outcome.is_ok_and(|outcome| outcome.is_err()), "not at once");
    let nobody = timeout(Duration::from_millis(50), listener.accept()).await;
    assert!(nobody.is_err(), "somebody connected");
}

#[test]
fn a_provider_on_this_machine_is_asked_without_the_proxy() {
    let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", proxy.local_addr().unwrap());
    let mut variables = Vec::new();
    for name in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"] {
        variables.push((name.to_owned(), address.clone()));
        variables.push((name.to_lowercase(), address.clone()));
    }
    // Whatever this machine excludes must not hide a mistake.
    variables.push(("NO_PROXY".to_owned(), String::new()));
    variables.push(("no_proxy".to_owned(), String::new()));
    let variables: Vec<_> = variables
        .iter()
        .map(|(name, value)| (name.as_str(), OsStr::new(value)))
        .collect();
    let test = "a_provider_on_this_machine_is_asked_without_the_proxy";
    if !run_again(test, &variables) {
        ask_both_ways();
        return;
    }
    proxy.set_nonblocking(true).unwrap();
    let mut asked = Vec::new();
    while let Ok((mut stream, _)) = proxy.accept() {
        let mut start = [0; 7];
        stream.set_nonblocking(false).unwrap();
        stream.read_exact(&mut start).unwrap();
        asked.push(String::from_utf8_lossy(&start).into_owned());
    }
    // The one tunnel shows that the variables work.
    assert_eq!(asked, ["CONNECT"]);
}

#[tokio::main(flavor = "current_thread")]
async fn ask_both_ways() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let mut server = JoinSet::new();
    server.spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let _ = stream.read(&mut [0; 1024]).await;
        let answer = b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nhi";
        stream.write_all(answer).await.unwrap();
    });
    let http = Http::new(Reach::ThisMachine).unwrap();
    let request = fetch(http.get(&Url::parse(&url).unwrap()));
    let answer = timeout(Duration::from_secs(5), request).await;
    assert_eq!(answer, Ok(Ok(b"hi".to_vec())));

    let http = Http::new(Reach::Network).unwrap();
    let tunnel = fetch(http.get(&Url::parse("https://auth.example.test/").unwrap()));
    assert!(timeout(Duration::from_secs(1), tunnel).await.is_err());
}

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Without certificates no connection can work. That is said plainly, not over and over, and the
/// file is read again once somebody has repaired it.
#[tokio::test(start_paused = true)]
async fn a_file_without_certificates_is_reported_and_read_again() {
    let file = ScratchFile::new("useless.pem");
    let test = "a_file_without_certificates_is_reported_and_read_again";
    if run_again(test, &[("SSL_CERT_FILE", file.0.as_os_str())]) {
        return;
    }
    let file = PathBuf::from(std::env::var_os("SSL_CERT_FILE").unwrap());
    let log = Log::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || writer.clone())
        .finish();
    let _logging = tracing::subscriber::set_default(subscriber);
    let server = TlsServer::start("127.0.0.1").await;
    for useless in [
        "",
        "garbage",
        "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n",
    ] {
        std::fs::write(&file, useless).unwrap();
        log.0.lock().unwrap().clear();
        let client = client_of(&server.url());
        for _ in 0..5 {
            let error = client.check().await.unwrap_err();
            assert!(matches!(error, Error::Unavailable(_)), "{error}");
            assert!(error.to_string().contains("SSL_CERT_FILE"), "{error}");
        }
        let text = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
        assert_eq!(text.matches("SSL_CERT_FILE").count(), 1, "{text}");
        assert!(text.contains("ERROR"), "{text}");

        std::fs::write(&file, &server.certificate).unwrap();
        advance(Duration::from_secs(10)).await;
        let before = server.requests();
        let error = client.check().await.unwrap_err();
        assert_eq!(server.requests(), before + 1, "still not trusted: {error}");
    }
}

/// The certificates are a pipe here, so reading them takes until somebody writes. Meanwhile the
/// only runtime thread has to go on.
#[tokio::test]
async fn reading_the_certificates_blocks_nobody() {
    let pipe = ScratchFile::new("pipe.pem");
    if std::env::var_os(AGAIN).is_none() {
        assert!(
            Command::new("mkfifo")
                .arg(&pipe.0)
                .status()
                .unwrap()
                .success()
        );
    }
    let test = "reading_the_certificates_blocks_nobody";
    if run_again(test, &[("SSL_CERT_FILE", pipe.0.as_os_str())]) {
        return;
    }
    let pipe = std::env::var_os("SSL_CERT_FILE").unwrap();
    let writer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(2));
        std::fs::write(pipe, "").unwrap();
    });
    let client = client_of(&Url::parse("https://127.0.0.1:1/").unwrap());
    let began = Instant::now();
    let outcome = timeout(Duration::from_millis(100), client.check()).await;
    let took = began.elapsed();
    writer.join().unwrap();
    assert!(outcome.is_err(), "it should still wait: {outcome:?}");
    assert!(
        took < Duration::from_secs(1),
        "the thread stood still for {took:?}"
    );
}
