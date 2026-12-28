use std::io::ErrorKind;
use std::net::Ipv4Addr;
use std::time::Instant;

use axum::Extension;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::get;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpSocket;
use tokio::sync::oneshot;
use tokio::task::JoinSet;
use zettel_db::Db;
use zettel_server::{Config, Haste, Hurry};
use zettel_test_support::unreachable_pool;

use super::*;

const HALF: &[u8] = b"GET /quick HTTP/1.1\r\nHost: x\r\n";

/// More than the systems on both ends hold for somebody who does not read.
const LARGE: usize = 64 * 1024 * 1024;

/// What an HTTP/2 client sends first: its preface, and settings that change nothing.
const HTTP2: &[u8] = b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n\0\0\0\x04\0\0\0\0\0";

/// How long a client may take less than it has to.
const SLOW: Duration = Duration::from_millis(300);

/// A large answer that keeps something from others.
fn keep(hurry: Hurry) -> Bytes {
    struct Kept(Vec<u8>, Hurry);
    impl AsRef<[u8]> for Kept {
        fn as_ref(&self) -> &[u8] {
            let Self(bytes, _hurry) = self;
            bytes
        }
    }
    Bytes::from_owner(Kept(vec![b'x'; LARGE], hurry))
}

/// Switches to a protocol that sends back whatever it gets.
async fn echo(State(state): State<AppState>, mut request: Request) -> impl IntoResponse {
    let upgrade = hyper::upgrade::on(&mut request);
    state.sockets().spawn(async move {
        let mut socket = TokioIo::new(upgrade.await.unwrap());
        let mut bytes = [0; 4];
        while socket.read_exact(&mut bytes).await.is_ok() {
            socket.write_all(&bytes).await.unwrap();
        }
    });
    let headers = [(header::CONNECTION, "upgrade"), (header::UPGRADE, "echo")];
    (StatusCode::SWITCHING_PROTOCOLS, headers)
}

struct Running {
    address: SocketAddr,
    state: AppState,
    stop: oneshot::Sender<()>,
    server: JoinSet<Result<()>>,
}

impl Running {
    /// A server that is patient for as many milliseconds.
    async fn start(idle: u64, stop: u64) -> Self {
        let state = AppState::new(
            Db::from_pool(unreachable_pool().unwrap()),
            Config::for_tests(),
        );
        let app = Router::new()
            .route("/quick", get(|| async { "done" }))
            .route(
                "/slow",
                get(|| async {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    "done"
                }),
            )
            .route("/never", get(std::future::pending::<()>))
            .route("/large", get(|| async { "x".repeat(LARGE) }))
            .route(
                "/keeps",
                get(|Extension(haste): Extension<Haste>| async move { keep(haste.hurry()) }),
            )
            .route("/echo", get(echo).with_state(state.clone()));
        let listener = listen((Ipv4Addr::UNSPECIFIED, 0).into()).unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tell, told) = oneshot::channel();
        let mut server = JoinSet::new();
        let patience = Patience {
            idle: Duration::from_millis(idle),
            slow: SLOW,
            stop: Duration::from_millis(stop),
        };
        let served = state.clone();
        server.spawn(async move {
            let stop = async {
                let _ = told.await;
            };
            serve(listener, app, &served, patience, stop).await
        });
        Self {
            address: (Ipv4Addr::LOCALHOST, port).into(),
            state,
            stop: tell,
            server,
        }
    }

    /// A connection from 127.0.0.`host`, on which `sent` was sent.
    async fn send(&self, host: u8, sent: &[u8]) -> TcpStream {
        let socket = TcpSocket::new_v4().unwrap();
        let from = Ipv4Addr::new(127, 0, 0, host);
        socket.bind((from, 0).into()).unwrap();
        let mut stream = socket.connect(self.address).await.unwrap();
        stream.write_all(sent).await.unwrap();
        stream
    }

    /// Stops the server, and returns how long that took.
    async fn stop(mut self) -> Duration {
        let before = Instant::now();
        self.stop.send(()).unwrap();
        self.server.join_next().await.unwrap().unwrap().unwrap();
        before.elapsed()
    }
}

/// Everything the server sends until it closes the connection.
async fn read_all_bytes(mut stream: TcpStream) -> Vec<u8> {
    let mut answer = Vec::new();
    match stream.read_to_end(&mut answer).await {
        Ok(_) => {}
        Err(error) => assert_eq!(error.kind(), ErrorKind::ConnectionReset),
    }
    answer
}

async fn read_all(stream: TcpStream) -> String {
    String::from_utf8(read_all_bytes(stream).await).unwrap()
}

fn request(path: &str) -> Vec<u8> {
    format!("GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").into_bytes()
}

async fn within<T>(limit: u64, work: impl Future<Output = T>) -> T {
    let limited = tokio::time::timeout(Duration::from_millis(limit), work);
    limited.await.expect("it took too long")
}

#[tokio::test]
async fn half_a_head_and_silence_are_closed_and_a_whole_request_is_answered() {
    let server = Running::start(200, 200).await;
    let (silent, half) = (server.send(1, b"").await, server.send(1, HALF).await);
    let mut slow = server.send(1, &request("/slow")).await;
    assert!(!within(2000, read_all(half)).await.contains("done"));
    assert_eq!(within(2000, read_all(silent)).await, "");
    // The time limit is for the head only.
    let mut answer = String::new();
    within(2000, slow.read_to_string(&mut answer))
        .await
        .unwrap();
    assert!(
        answer.starts_with("HTTP/1.1 200") && answer.ends_with("done"),
        "{answer}"
    );
    server.stop().await;
}

/// HTTP/2 has no limit for a client that says hello and then nothing, so the server does not speak it.
#[tokio::test]
async fn http2_is_refused() {
    let server = Running::start(60_000, 200).await;
    let stream = server.send(1, HTTP2).await;
    within(2000, read_all_bytes(stream)).await;
    server.stop().await;
}

#[tokio::test]
async fn an_upgraded_connection_outlives_the_limits() {
    let server = Running::start(200, 1000).await;
    let ask = "GET /echo HTTP/1.1\r\nHost: x\r\nConnection: upgrade\r\nUpgrade: echo\r\n\r\n";
    let mut socket = server.send(1, ask.as_bytes()).await;
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.push(socket.read_u8().await.unwrap());
    }
    assert!(head.starts_with(b"HTTP/1.1 101"));
    for word in [b"ping", b"pong"] {
        tokio::time::sleep(Duration::from_millis(400)).await;
        socket.write_all(word).await.unwrap();
        let mut answer = [0; 4];
        within(2000, socket.read_exact(&mut answer)).await.unwrap();
        assert_eq!(&answer, word);
    }
    drop(socket);
    assert!(server.stop().await < Duration::from_millis(900));
}

/// Two answers directly after each other. The second must not wait until the client has confirmed the first.
#[tokio::test]
async fn small_answers_do_not_wait_for_each_other() {
    let server = Running::start(5000, 1000).await;
    let ask = "GET /echo HTTP/1.1\r\nHost: x\r\nConnection: upgrade\r\nUpgrade: echo\r\n\r\n";
    let mut socket = server.send(1, ask.as_bytes()).await;
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.push(socket.read_u8().await.unwrap());
    }
    let mut took = Vec::new();
    for _ in 0..41 {
        let sent = Instant::now();
        socket.write_all(b"pingpong").await.unwrap();
        let mut answer = [0; 8];
        within(5000, socket.read_exact(&mut answer)).await.unwrap();
        took.push(sent.elapsed());
    }
    took.sort_unstable();
    // Nearly all of them would take 40 ms. A busy machine makes some slow, and not three quarters.
    let quick = took[took.len() / 4];
    assert!(quick < Duration::from_millis(20), "{took:?}");
    drop(socket);
    server.stop().await;
}

/// Everybody comes back at once, and the server has not come to the first of them yet.
#[tokio::test]
async fn many_connections_can_wait_to_be_accepted() {
    let listener = listen((Ipv4Addr::LOCALHOST, 0).into()).unwrap();
    let address = listener.local_addr().unwrap();
    let mut waiting = Vec::new();
    for _ in 0..500 {
        // Without room, this would only be tried again.
        let connected = within(5000, TcpStream::connect(address)).await;
        waiting.push(connected.unwrap());
    }
}

/// What the system holds for a client counts for the server.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn little_waits_in_the_system_for_a_client_that_does_not_read() {
    let listener = listen((Ipv4Addr::LOCALHOST, 0).into()).unwrap();
    let client = TcpSocket::new_v4().unwrap();
    client.set_recv_buffer_size(4096).unwrap();
    let address = listener.local_addr().unwrap();
    let (_client, accepted) = tokio::join!(client.connect(address), listener.accept());
    let (stream, _) = accepted.unwrap();
    prepare(&stream).unwrap();
    let mut taken = 0;
    let waits = Duration::from_millis(200);
    while let Ok(writable) = tokio::time::timeout(waits, stream.writable()).await {
        writable.unwrap();
        taken += stream.try_write(&[0; 16 << 10]).unwrap_or_default();
    }
    assert!((64 << 10..512 << 10).contains(&taken), "{taken}");
}

/// Somebody asks for something large and does not read it.
#[tokio::test]
async fn an_answer_that_nobody_reads_is_given_up() {
    let server = Running::start(300, 60_000).await;
    let deaf = server.send(1, &request("/large")).await;
    tokio::time::sleep(Duration::from_millis(1000)).await;
    let read = within(5000, read_all_bytes(deaf)).await.len();
    assert!(read < LARGE, "all of it was sent");
    server.stop().await;
}

/// The time for one that keeps something from others is over long before that of the other one.
#[tokio::test]
async fn an_answer_that_keeps_something_from_others_is_given_up_earlier() {
    let server = Running::start(60_000, 60_000).await;
    let keeps = server.send(1, &request("/keeps")).await;
    let other = server.send(1, &request("/large")).await;
    tokio::time::sleep(SLOW * 4).await;
    let read = within(5000, read_all_bytes(keeps)).await.len();
    assert!(read < LARGE, "all of it was sent");
    let read = within(5000, read_all_bytes(other)).await.len();
    assert!(read > LARGE, "it ended after {read} bytes");
    server.stop().await;
}

/// It takes three times as long as the limit, and never stands still that long.
#[tokio::test]
async fn an_answer_that_is_read_slowly_is_sent_to_the_end() {
    let server = Running::start(500, 60_000).await;
    let mut slow = server.send(1, &request("/large")).await;
    let (began, mut read) = (Instant::now(), 0);
    let mut part = vec![0; 4 * 1024 * 1024];
    loop {
        let count = slow.read(&mut part).await.unwrap();
        if count == 0 {
            break;
        }
        read += count;
        // 1.6 seconds in all.
        let due = Duration::from_micros(u64::try_from(read).unwrap() / 40);
        tokio::time::sleep(due.saturating_sub(began.elapsed())).await;
    }
    assert!(read > LARGE, "{read}");
    assert!(began.elapsed() > Duration::from_millis(1500));
    server.stop().await;
}

/// One client opens as many connections as it can, and sends half a request on each.
#[tokio::test]
async fn one_client_cannot_keep_the_others_out() {
    let server = Running::start(60_000, 200).await;
    let mut open = Vec::new();
    for _ in 0..150 {
        open.push(server.send(1, HALF).await);
    }
    let refused = server.send(1, HALF).await;
    assert_eq!(within(2000, read_all(refused)).await, "");
    let other = server.send(2, &request("/quick")).await;
    assert!(within(2000, read_all(other)).await.ends_with("done"));
    // A place that is given back can be used.
    drop(open.pop());
    let again = async {
        loop {
            let stream = server.send(1, &request("/quick")).await;
            if read_all(stream).await.ends_with("done") {
                break;
            }
        }
    };
    within(2000, again).await;
    server.stop().await;
}

#[tokio::test]
async fn stopping_finishes_what_is_under_way_and_waits_no_longer() {
    let server = Running::start(60_000, 1000).await;
    let slow = server.send(1, &request("/slow")).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let address = server.address;
    let (took, answer) = tokio::join!(server.stop(), read_all(slow));
    assert!(answer.ends_with("done"), "{answer}");
    assert!(took < Duration::from_millis(900), "{took:?}");
    assert!(TcpStream::connect(address).await.is_err());

    for stuck in [HALF.to_vec(), request("/never")] {
        let server = Running::start(60_000, 300).await;
        let stuck = server.send(1, &stuck).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        let took = server.stop().await;
        assert!(took < Duration::from_secs(2), "{took:?}");
        assert!(!read_all(stuck).await.contains("done"));
    }
}

/// Like a WebSocket, which ends when the server says so.
#[tokio::test]
async fn stopping_tells_the_sockets_and_waits_for_them() {
    let server = Running::start(60_000, 2000).await;
    let (told, state) = (server.state.shutdown().clone(), server.state.clone());
    let (tell, ended) = oneshot::channel();
    state.sockets().spawn(async move {
        told.cancelled().await;
        tokio::time::sleep(Duration::from_millis(200)).await;
        let _ = tell.send(());
    });
    let took = server.stop().await;
    assert!(took >= Duration::from_millis(200), "{took:?}");
    ended.await.unwrap();
}
