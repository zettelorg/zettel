//! What is sent again, what is not, and what is said meanwhile.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use axum::http::header;
use axum::response::IntoResponse as _;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;
use tokio::task::JoinSet;

use crate::support::{FOR_LONG, Fake, Home, ID, error, json, token};

#[tokio::test]
async fn too_fast_is_tried_again_after_the_pause_that_the_server_asks_for() {
    let server = Fake::start(|_, before| match before {
        0 | 1 => {
            let mut answer = error(429, "rate_limited", "too many attempts", None);
            let headers = answer.headers_mut();
            headers.insert(header::RETRY_AFTER, before.to_string().parse().unwrap());
            answer
        }
        _ => json(201, r#"{"id":"1"}"#),
    })
    .await;
    let home = Home::with_token(&server);
    let started = Instant::now();
    home.run("groups create --name Parents").await.printed();
    assert!(started.elapsed() >= Duration::from_secs(1));
    assert_eq!(server.seen().len(), 3);
}

#[tokio::test]
async fn a_long_pause_is_not_waited_for() {
    let server = Fake::start(|_, _| {
        let mut answer = error(429, "rate_limited", "too many attempts", None);
        answer
            .headers_mut()
            .insert(header::RETRY_AFTER, "600".parse().unwrap());
        answer
    })
    .await;
    let ran = Home::with_token(&server).run("groups list").await;
    assert_eq!(
        ran.failed(7),
        "ztl: rate_limited: too many attempts. Try again later\n"
    );
    assert_eq!(server.seen().len(), 1);
}

/// A change as well as a search, which is a POST that reads.
#[tokio::test]
async fn a_request_is_sent_again_when_the_server_is_away_for_a_moment() {
    let search = format!("raw POST /api/workspaces/{ID}/search --body -");
    for (status, code) in [
        (503, Some("unavailable")),
        (504, Some("outcome_unknown")),
        // Of a proxy, which does not reach the server for a moment.
        (502, None),
        (503, None),
        (504, None),
    ] {
        for (command, is_change) in [
            ("groups list", false),
            ("groups create --name x", true),
            (search.as_str(), false),
        ] {
            let server = Fake::start(move |_, before| match before {
                0 => match code {
                    Some(code) => error(status, code, "the database does not answer", None),
                    None => json(status, "<html>"),
                },
                _ => json(200, "[1]"),
            })
            .await;
            let home = Home::with_token(&server);
            home.run_with(command, "{}").await.printed();
            let seen = server.seen();
            let keys: Vec<_> = seen.iter().map(|it| it.header("change-key")).collect();
            let [first, again] = keys.as_slice() else {
                panic!("{command}: {keys:?}");
            };
            assert_eq!((first, first.is_some()), (again, is_change), "{command}");
        }
    }
}

/// Whoever ends it with Ctrl-C would hear it from nobody.
#[tokio::test(flavor = "multi_thread")]
async fn a_person_who_waits_is_told_that_it_may_be_done() {
    let server = Fake::start(|_, before| match before {
        0 => error(503, "unavailable", "it is away", None),
        _ => json(201, r#"{"id":"1","name":"x"}"#),
    })
    .await;
    let home = Home::with_token(&server);
    let mut terminal = home.at_terminal("groups create --name x");
    assert_eq!(terminal.ends(), 0);
    let screen = terminal.screen();
    let (told, _) = screen.split_once("name: x").unwrap();
    assert!(told.contains("it may have been done"), "{screen}");
}

/// What makes a route one of them is in `repeat.rs`.
#[tokio::test]
async fn a_change_that_nobody_could_tell_from_a_second_one_is_sent_once() {
    for (status, code) in [(503, "unavailable"), (504, "outcome_unknown")] {
        for command in [
            "pages record-visit ID",
            "session confirm-connection --id ID",
            "raw POST /api/new",
        ] {
            let server = Fake::start(move |_, _| error(status, code, "it is down", None)).await;
            let home = Home::with_profile(&server.address);
            home.keep_session(&server.address);
            let ran = home.run(&command.replace("ID", ID)).await;
            assert!(ran.failed(8).contains("It may have been done"), "{ran:?}");
            assert_eq!(server.seen().len(), 1, "{command}");
        }
    }
}

/// Nobody else asks for anything in it: a server of another test may have had the same port a moment ago, and what
/// still looks for that one arrives here too.
const ELSEWHERE: &str = "0192f3a4-5b6c-7d8e-9f00-665544332211";

/// A server whose first connection for [`ELSEWHERE`] breaks after the request has arrived. How many there were.
async fn breaks_once() -> (String, Arc<AtomicUsize>, JoinSet<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let count = Arc::new(AtomicUsize::new(0));
    let connections = Arc::clone(&count);
    let mut serving = JoinSet::new();
    serving.spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0; 4096];
            let read = socket.read(&mut request).await.unwrap_or(0);
            if !String::from_utf8_lossy(&request[..read]).contains(ELSEWHERE) {
                continue;
            }
            let before = connections.fetch_add(1, Ordering::SeqCst);
            if before > 0 {
                let answer = "HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\n[]";
                socket.write_all(answer.as_bytes()).await.unwrap();
            }
        }
    });
    (address, count, serving)
}

#[tokio::test]
async fn a_connection_that_breaks_is_tried_again_unless_that_could_do_it_twice() {
    for (command, code, connections) in [
        ("groups list".to_owned(), 0, 2),
        ("groups create --name x".to_owned(), 0, 2),
        (format!("raw POST /api/workspaces/{ELSEWHERE}/new"), 8, 1),
    ] {
        let (address, count, _serving) = breaks_once().await;
        let home = Home::new()
            .set("ZTL_SERVER", &address)
            .set("ZTL_TOKEN", &token())
            .set("ZTL_WORKSPACE", ELSEWHERE);
        let ran = home.run(&command).await;
        assert_eq!(ran.code, code, "{ran:?}");
        assert_eq!(count.load(Ordering::SeqCst), connections, "{command}");
        if code != 0 {
            let said = format!("ztl: no answer from {address}: ");
            assert!(ran.err.starts_with(&said), "{ran:?}");
            assert!(ran.err.contains("It may have been done"), "{ran:?}");
        }
    }
}

/// The last try says of itself that it changed nothing, and knows nothing of the first one.
#[tokio::test]
async fn a_try_that_came_too_slowly_does_not_speak_for_the_one_before() {
    for is_lost in [true, false] {
        let server = Fake::start(move |_, before| match before {
            // What serves the connection ends with it, and nothing of an answer arrives.
            0 if is_lost => panic!("it hangs up"),
            0 => error(503, "unavailable", "it is away", None),
            _ => {
                let slow = "this request came too slowly and changed nothing";
                (FOR_LONG, error(503, "unavailable", slow, None)).into_response()
            }
        })
        .await;
        let ran = Home::with_token(&server)
            .run("groups create --name x")
            .await;
        let said = ran.failed(8);
        assert!(
            said.contains("It may have been done: check first"),
            "{said}"
        );
        assert_eq!(server.seen().len(), 2);
    }
}
