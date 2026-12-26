use std::io::ErrorKind;
use std::net::Ipv4Addr;
use std::time::Instant;

use axum::routing::get;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpSocket;
use tokio::sync::oneshot;
use tokio::task::JoinSet;
use zettel_db::Db;
use zettel_server::Config;
use zettel_test_support::unreachable_pool;

use super::*;

const HALF: &[u8] = b"GET /quick HTTP/1.1\r\nHost: x\r\n";

struct Running {
    address: SocketAddr,
    state: AppState,
    stop: oneshot::Sender<()>,
    server: JoinSet<Result<()>>,
}

impl Running {
    /// A server that is patient for as many milliseconds.
    async fn start(head: u64, stop: u64) -> Self {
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
            .route("/never", get(std::future::pending::<()>));
        let listener = TcpListener::bind("0.0.0.0:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tell, told) = oneshot::channel();
        let mut server = JoinSet::new();
        let patience = Patience {
            head: Duration::from_millis(head),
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
async fn read_all(mut stream: TcpStream) -> String {
    let mut answer = Vec::new();
    match stream.read_to_end(&mut answer).await {
        Ok(_) => {}
        Err(error) => assert_eq!(error.kind(), ErrorKind::ConnectionReset),
    }
    String::from_utf8(answer).unwrap()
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
