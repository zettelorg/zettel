//! Whom the client connects to, tried with the real client, plain sockets on this machine and a lookup that says
//! what a test wants.
//!
//! Which proxy is used and which certificates count comes from the environment, and a test cannot change its own.
//! Such a test runs itself again in a second process that has the right one.

use std::collections::VecDeque;
use std::ffi::OsStr;
use std::io::{Read as _, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use reqwest::Method;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::task::JoinSet;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::ServerConfig;
use tokio_rustls::rustls::crypto::CryptoProvider;
use tokio_rustls::rustls::pki_types::PrivateKeyDer;
use url::Url;

use super::*;

const KEY: &str = "sk-made-up-0123456789";
/// A public address. Nothing here connects to it.
const SITE: &str = "93.184.216.34";
/// An address that is kept for examples: it is not of the network of the server, and nobody has it.
const NOBODYS: &str = "192.0.2.1";
const CLOUD: &str = "169.254.169.254";
const OK: &str = "HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nhi";
const NO_WAY: &str = "HTTP/1.1 502 Bad Gateway\r\ncontent-length: 0\r\n\r\n";

/// Set in the second process.
const AGAIN: &str = "ZETTEL_AI_TEST_AGAIN";

/// Runs `test` in a second process with these variables. `false` in that process.
fn run_again(test: &str, variables: &[(&str, &OsStr)]) -> bool {
    if std::env::var_os(AGAIN).is_some() {
        return false;
    }
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["--exact", &format!("network::tests::{test}")]);
    // This machine's own list of certificates must not help.
    command.env("SSL_CERT_DIR", "");
    command.env(AGAIN, "1").envs(variables.iter().copied());
    let output = command.output().unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{text}");
    assert!(text.contains("1 passed"), "it did not run: {text}");
    true
}

/// A server of plain sockets on this machine. It keeps every connection open and answers each request on it, so
/// that a client which used a connection twice could. It counts the connections and keeps what was asked.
struct Raw {
    at: SocketAddr,
    connections: Arc<AtomicUsize>,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Raw {
    fn start(answer: &'static str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = listener.local_addr().unwrap();
        let connections = Arc::new(AtomicUsize::new(0));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (counted, kept) = (Arc::clone(&connections), Arc::clone(&asked));
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                counted.fetch_add(1, Ordering::SeqCst);
                let kept = Arc::clone(&kept);
                thread::spawn(move || serve(stream, &kept, answer));
            }
        });
        Self {
            at,
            connections,
            asked,
        }
    }

    fn port(&self) -> u16 {
        self.at.port()
    }

    fn connections(&self) -> usize {
        self.connections.load(Ordering::SeqCst)
    }

    /// The head of every request, in the order in which they came.
    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

/// Answers every request without a body that comes on one connection, until the other side closes it.
fn serve(mut stream: TcpStream, kept: &Mutex<Vec<String>>, answer: &str) {
    let mut unread = Vec::new();
    loop {
        let end = loop {
            if let Some(at) = unread.windows(4).position(|it| it == b"\r\n\r\n") {
                break at + 4;
            }
            let mut some = [0_u8; 4096];
            match stream.read(&mut some) {
                Ok(0) | Err(_) => return,
                Ok(read) => unread.extend_from_slice(&some[..read]),
            }
        };
        let head: Vec<u8> = unread.drain(..end).collect();
        let head = String::from_utf8_lossy(&head).into_owned();
        kept.lock().unwrap().push(head);
        if stream.write_all(answer.as_bytes()).is_err() {
            return;
        }
    }
}

/// Says what it is told to: one answer for each time it is asked, and the last of them from then on.
struct Told {
    answers: Mutex<VecDeque<Vec<IpAddr>>>,
    asked: Mutex<Vec<String>>,
}

impl Told {
    fn new(answers: &[&[&str]]) -> Arc<Self> {
        let parsed = |answer: &&[&str]| answer.iter().map(|ip| ip.parse().unwrap()).collect();
        Arc::new(Self {
            answers: Mutex::new(answers.iter().map(parsed).collect()),
            asked: Mutex::default(),
        })
    }

    /// The names that it was asked for, once for each time.
    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

impl Names for Told {
    fn look_up<'a>(&'a self, name: &'a str) -> Found<'a> {
        self.asked.lock().unwrap().push(name.to_owned());
        let mut answers = self.answers.lock().unwrap();
        let answer = if answers.len() > 1 {
            answers.pop_front()
        } else {
            answers.front().cloned()
        };
        Box::pin(async move { Ok(answer.unwrap_or_default()) })
    }
}

fn network(address: &str, names: &Arc<Told>) -> Network {
    let address = Address::parse(address).unwrap();
    Network::with(&address, Arc::clone(names) as Arc<dyn Names>).unwrap()
}

/// Sends `request` and reads the answer to its end, so that the connection is free for whoever would use it again.
async fn sent(network: &Network, request: Request) -> Result<u16, Trouble> {
    let answer = network.execute(request).await;
    let answer = answer.map_err(|unsent| unsent.why())?;
    let status = answer.status().as_u16();
    answer.bytes().await.map_err(|error| why(&error))?;
    Ok(status)
}

/// Asks for the models with the key, and says what came of it.
async fn ask(network: &Network) -> Result<u16, Trouble> {
    let request = network.get("models").bearer_auth(KEY);
    sent(network, request.build().unwrap()).await
}

#[test]
fn a_refused_address_is_found_below_other_errors() {
    #[derive(Debug, thiserror::Error)]
    #[error("around it")]
    struct Around(#[source] Box<dyn Error + Send + Sync>);

    let refused = Around(Box::new(Around(NotAllowed(Shut::NobodyThere).into())));
    assert_eq!(why(&refused), Trouble::AddressNotAllowed);
    let elsewhere = Around(NotAllowed(Shut::LeadsElsewhere).into());
    assert_eq!(why(&elsewhere), Trouble::LeadsOutside);
    let gone = Around("nobody is there".into());
    assert_eq!(why(&gone), Trouble::NotReached);
}

/// What the lookup of this machine and the door say to `name`, for the provider at `address`.
fn lookup(address: &str, name: &str) -> Resolving {
    let door = Address::parse(address).unwrap().door().clone();
    let names: Arc<dyn Names> = Arc::new(System);
    Lookup { door, names }.resolve(name.parse().unwrap())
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
    let refused = lookup("http://ollama.lan:11434/v1", SITE).await;
    let refused = refused.err().expect("a public address");
    assert_eq!(why(refused.as_ref()), Trouble::LeadsOutside);
    let refused = lookup("https://llm.example.org/v1", CLOUD).await;
    let refused = refused.err().expect("where clouds give out credentials");
    assert_eq!(why(refused.as_ref()), Trouble::AddressNotAllowed);
}

/// Whoever answers for a name decides which addresses it has, and in which order. One that the door does not let
/// through spoils the others, wherever it stands, and nothing is connected to: not the good one either.
#[tokio::test]
async fn one_address_that_is_not_allowed_spoils_all_before_anything_is_connected_to() {
    let provider = Raw::start(OK);
    let address = format!("http://ollama.lan:{}/v1", provider.port());
    for (found, trouble) in [
        (["127.0.0.1", SITE], Trouble::LeadsOutside),
        ([SITE, "127.0.0.1"], Trouble::LeadsOutside),
        (["127.0.0.1", CLOUD], Trouble::AddressNotAllowed),
        ([CLOUD, "127.0.0.1"], Trouble::AddressNotAllowed),
    ] {
        let names = Told::new(&[&found]);
        let asked = ask(&network(&address, &names)).await;
        assert_eq!(asked, Err(trouble), "{found:?}");
        assert_eq!(names.asked(), ["ollama.lan"], "{found:?}");
    }
    assert_eq!(provider.connections(), 0);
    // The same name with the good address alone is asked.
    let names = Told::new(&[&["127.0.0.1"]]);
    assert_eq!(ask(&network(&address, &names)).await, Ok(200));
    assert_eq!(provider.connections(), 1);
}

/// A name that says something else the second time: it is asked once for a connection, and the answer that the
/// door saw is the one that is connected to. `127.0.0.2` is this machine as well, and nothing listens there.
#[tokio::test]
async fn what_is_connected_to_is_the_answer_that_the_door_saw() {
    let provider = Raw::start(OK);
    let address = format!("http://ollama.lan:{}/v1", provider.port());
    let names = Told::new(&[&["127.0.0.1"], &["127.0.0.2"]]);
    assert_eq!(ask(&network(&address, &names)).await, Ok(200));
    assert_eq!(names.asked(), ["ollama.lan"]);
    assert_eq!(provider.connections(), 1);
    let asked = provider.asked();
    assert!(
        asked[0].starts_with("GET /v1/models HTTP/1.1\r\n"),
        "{asked:?}"
    );
    assert!(asked[0].contains(&format!("Bearer {KEY}")), "{asked:?}");
}

/// The provider keeps its connections open. The second request does not go over the first one all the same: its
/// name is looked up again, and what it leads to now is refused, where a connection that was kept would have been
/// used without a look.
#[tokio::test]
async fn a_second_request_is_looked_at_like_the_first() {
    let provider = Raw::start(OK);
    let address = format!("http://ollama.lan:{}/v1", provider.port());
    let names = Told::new(&[&["127.0.0.1"], &[NOBODYS]]);
    let network = network(&address, &names);
    assert_eq!(ask(&network).await, Ok(200));
    assert_eq!(ask(&network).await, Err(Trouble::LeadsOutside));
    assert_eq!(names.asked(), ["ollama.lan", "ollama.lan"]);
    assert_eq!((provider.connections(), provider.asked().len()), (1, 1));
}

/// For a number nobody is asked, and every request is a connection of its own as well.
#[tokio::test]
async fn every_request_to_a_number_is_a_connection_of_its_own() {
    let provider = Raw::start(OK);
    let names = Told::new(&[&[SITE]]);
    let network = network(&format!("http://127.0.0.1:{}/v1", provider.port()), &names);
    for _ in 0..3 {
        assert_eq!(ask(&network).await, Ok(200));
    }
    assert_eq!((provider.connections(), provider.asked().len()), (3, 3));
    assert!(names.asked().is_empty());
}

/// The door has read one scheme, one name or number and one port. A request for anything else is not sent, whoever
/// wrote it: a number in it would be connected to without a look at it.
#[tokio::test]
async fn a_request_for_another_address_is_not_sent() {
    let (provider, other) = (Raw::start(OK), Raw::start(OK));
    let (port, names) = (provider.port(), Told::new(&[&["127.0.0.1"]]));
    for (entered, elsewhere) in [
        (
            "http://127.0.0.1",
            format!("http://127.0.0.1:{}", other.port()),
        ),
        ("http://127.0.0.1", format!("http://localhost:{port}")),
        ("http://127.0.0.1", format!("https://127.0.0.1:{port}")),
        ("http://127.0.0.1", format!("http://127.0.0.2:{port}")),
        ("http://ollama.lan", format!("http://127.0.0.1:{port}")),
        ("http://ollama.lan", format!("http://other.lan:{port}")),
        (
            "http://ollama.lan",
            format!("http://ollama.lan:{}", other.port()),
        ),
    ] {
        let network = network(&format!("{entered}:{port}/v1"), &names);
        let url = Url::parse(&format!("{elsewhere}/v1/models")).unwrap();
        let unsent = network.execute(Request::new(Method::GET, url)).await;
        let unsent = unsent.err().expect("nothing is sent");
        assert!(matches!(unsent, Unsent::Elsewhere), "{elsewhere}: {unsent}");
        assert_eq!(unsent.why(), Trouble::BadAnswer);
    }
    assert!(names.asked().is_empty());
    assert_eq!((provider.connections(), other.connections()), (0, 0));
    // Any path at the address that was entered goes.
    for entered in ["http://127.0.0.1", "http://ollama.lan"] {
        let network = network(&format!("{entered}:{port}/v1"), &names);
        let url = Url::parse(&format!("{entered}:{port}/elsewhere")).unwrap();
        assert_eq!(
            sent(&network, Request::new(Method::GET, url)).await,
            Ok(200)
        );
    }
    assert_eq!((provider.connections(), other.connections()), (2, 0));
}

/// A proxy in the environment gets nothing: it would look names up by itself, and read the key where the address
/// is `http`. A client that listens to the environment goes through it, which shows that the variables work.
#[test]
fn no_proxy_of_the_environment_is_asked() {
    let proxy = Raw::start(NO_WAY);
    let address = format!("http://{}", proxy.at);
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
    if !run_again("no_proxy_of_the_environment_is_asked", &variables) {
        ask_beside_the_proxy();
        return;
    }
    let asked = proxy.asked();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(asked[0].contains("/through-the-proxy"), "{asked:?}");
    assert!(!asked[0].contains(KEY), "{asked:?}");
}

/// In the second process, which has a proxy in its environment.
#[tokio::main(flavor = "current_thread")]
async fn ask_beside_the_proxy() {
    let provider = Raw::start(OK);
    let names = Told::new(&[&["127.0.0.1"]]);
    for entered in ["http://127.0.0.1", "http://ollama.lan"] {
        let network = network(&format!("{entered}:{}/v1", provider.port()), &names);
        assert_eq!(ask(&network).await, Ok(200), "{entered}");
    }
    let asked = provider.asked();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert!(asked.iter().all(|head| head.contains(KEY)), "{asked:?}");
    // The same provider, asked by a client that does what the environment says.
    let obedient = reqwest::Client::builder().build().unwrap();
    let url = format!("http://127.0.0.1:{}/through-the-proxy", provider.port());
    let answer = obedient.get(url).send().await.unwrap();
    assert_eq!(answer.status().as_u16(), 502);
    assert_eq!(provider.asked().len(), 2);
}

/// A path that nothing uses, and that is empty again afterwards, however the test ends.
struct ScratchFile(PathBuf);

impl ScratchFile {
    fn new(name: &str) -> Self {
        let name = format!("zettel-ai-{}-{name}", std::process::id());
        Self(std::env::temp_dir().join(name))
    }
}

impl Drop for ScratchFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// An HTTPS server on 127.0.0.1 with a certificate of its own making for that address.
struct TlsServer {
    port: u16,
    certificate: String,
    asked: Arc<AtomicUsize>,
    _tasks: JoinSet<()>,
}

impl TlsServer {
    async fn start() -> Self {
        zettel_tls::use_ring();
        let made = rcgen::generate_simple_self_signed(["127.0.0.1".to_owned()]).unwrap();
        let key = PrivateKeyDer::try_from(made.signing_key.serialize_der()).unwrap();
        let provider = Arc::clone(CryptoProvider::get_default().unwrap());
        let config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![made.cert.der().clone()], key)
            .unwrap();
        let acceptor = TlsAcceptor::from(Arc::new(config));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let asked = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&asked);
        let mut tasks = JoinSet::new();
        tasks.spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let Ok(mut stream) = acceptor.accept(stream).await else {
                    continue;
                };
                if stream.read(&mut [0; 1024]).await.is_ok_and(|read| read > 0) {
                    count.fetch_add(1, Ordering::SeqCst);
                    let _ = stream.write_all(OK.as_bytes()).await;
                }
            }
        });
        Self {
            port,
            certificate: made.cert.pem(),
            asked,
            _tasks: tasks,
        }
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
}

/// Over `https` a provider is asked only if this machine knows who vouches for its certificate. The environment
/// can name more certificates that count (`SSL_CERT_FILE`), and nothing turns the check off: a provider whose
/// certificate nobody knows is told nothing, and does not get the key.
#[tokio::test]
async fn a_provider_whose_certificate_nobody_vouches_for_is_told_nothing() {
    let file = ScratchFile::new("trusted.pem");
    let test = "a_provider_whose_certificate_nobody_vouches_for_is_told_nothing";
    if run_again(test, &[("SSL_CERT_FILE", file.0.as_os_str())]) {
        return;
    }
    let file = PathBuf::from(std::env::var_os("SSL_CERT_FILE").unwrap());
    let (known, unknown) = (TlsServer::start().await, TlsServer::start().await);
    std::fs::write(&file, &known.certificate).unwrap();
    let names = Told::new(&[&["127.0.0.1"]]);
    for entered in ["https://127.0.0.1", "https://llm.example.org"] {
        let to = |server: &TlsServer| network(&format!("{entered}:{}/v1", server.port), &names);
        assert_eq!(
            ask(&to(&unknown)).await,
            Err(Trouble::NotReached),
            "{entered}"
        );
    }
    assert_eq!(unknown.asked(), 0);
    // The one that this machine knows answers, by the number that its certificate is for.
    let network = network(&format!("https://127.0.0.1:{}/v1", known.port), &names);
    assert_eq!(ask(&network).await, Ok(200));
    assert_eq!(known.asked(), 1);
}
