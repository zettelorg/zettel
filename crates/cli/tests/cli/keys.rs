//! The key that names each change, and what is said when a change with that key was made before.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::http::header;
use axum::response::IntoResponse as _;
use serde_json::{Value, json};

use crate::support::{Fake, Home, ID, error, json};

/// One key for each change, however often it is sent, and none for what only reads.
#[tokio::test]
async fn a_change_has_one_key_and_the_next_one_another() {
    let count = Arc::new(AtomicUsize::new(0));
    let busy_at_first = Arc::clone(&count);
    let server = Fake::start(move |_, _| {
        if busy_at_first.fetch_add(1, Ordering::SeqCst) == 0 {
            let wait = [(header::RETRY_AFTER, "1")];
            return (wait, error(429, "rate_limited", "too many", None)).into_response();
        }
        json(201, r#"{"id":"1","name":"x"}"#)
    })
    .await;
    let home = Home::with_token(&server);
    home.run("groups create --name x").await.printed();
    home.run("groups create --name x").await.printed();
    home.run("groups list").await.printed();
    let seen = server.seen();
    let keys: Vec<_> = seen.iter().map(|it| it.header("change-key")).collect();
    let [Some(first), Some(again), Some(second), None] = keys.as_slice() else {
        panic!("{keys:?}");
    };
    assert_eq!(first, again, "the same change, sent again after a 429");
    assert_ne!(first, second, "another change");
    assert_eq!(first.len(), 36, "{first}");
}

const PAGE: &str = r#"{"kind":"page","page_id":"0192a000-0000-7000-8000-00000000000a"}"#;
const TOKEN: &str = r#"{"kind":"token","token_id":"0192a000-0000-7000-8000-00000000000b"}"#;

fn done_before(made: &str) -> String {
    format!(
        r#"{{"code":"already_done","message":"this was done already","field":null,"made":{made}}}"#
    )
}

/// A server that does what it is asked for the first time, and does not get to say so.
async fn does_it_and_goes_away(status: u16, code: &'static str, made: &'static str) -> Fake {
    Fake::start(move |_, before| match before {
        0 => error(status, code, "no answer in time", None),
        _ => json(409, &done_before(made)),
    })
    .await
}

/// What was asked for is done, and a script goes on.
#[tokio::test]
async fn a_change_that_was_done_the_first_time_is_a_success() {
    for (status, code) in [(503, "unavailable"), (504, "outcome_unknown")] {
        let server = does_it_and_goes_away(status, code, PAGE).await;
        let home = Home::with_token(&server);
        let ran = home.run(&format!("pages trash {ID}")).await;
        let want = "ztl: it was done once, and its answer was lost on the way. Do not repeat it: it is about \
                    the page 0192a000-0000-7000-8000-00000000000a\n";
        assert_eq!(
            (ran.code, ran.out.as_str(), ran.err.as_str()),
            (0, "", want)
        );
        let seen = server.seen();
        let [first, again] = seen.as_slice() else {
            panic!("{seen:?}");
        };
        assert!(first.header("change-key").is_some());
        assert_eq!(first.header("change-key"), again.header("change-key"));
        assert_eq!((&first.line, &first.body), (&again.line, &again.body));
    }
    // A program gets an answer that says so, and what was made.
    let server = does_it_and_goes_away(503, "unavailable", PAGE).await;
    let home = Home::with_token(&server);
    let ran = home.run(&format!("pages trash {ID} -o json")).await;
    assert_eq!(ran.code, 0, "{ran:?}");
    let answer: Value = serde_json::from_str(&ran.out).unwrap();
    let made: Value = serde_json::from_str(PAGE).unwrap();
    assert_eq!(answer, json!({ "done": true, "made": made }));
}

/// Whoever wanted the secret does not have it, so no script goes on as if it had.
#[tokio::test]
async fn a_change_whose_secret_was_lost_is_none() {
    let server = does_it_and_goes_away(503, "unavailable", TOKEN).await;
    let home = Home::with_profile(&server.address);
    home.keep_session(&server.address);
    let make = "tokens create --name x --scope read --lifetime week --reach.kind workspace \
                --reach.mcp refused --yes";
    let ran = home.run(make).await;
    let said = ran.failed(10);
    let take_back = "`ztl tokens revoke 0192a000-0000-7000-8000-00000000000b`";
    assert!(said.contains(take_back), "{said}");
    assert_eq!(server.changes().len(), 2);
}

/// What the last request was told says nothing about the first one, but for its own reason, in JSON as ever.
#[tokio::test]
async fn a_change_that_may_be_done_is_not_called_undone_by_the_last_try() {
    let server = Fake::start(|_, before| match before {
        0 => error(503, "unavailable", "it is away", None),
        _ => {
            let words = "so ".repeat(1000);
            let wait = [(header::RETRY_AFTER, "600")];
            (wait, error(429, "rate_limited", &words, None)).into_response()
        }
    })
    .await;
    let home = Home::with_token(&server);
    let ran = home.run("groups create --name x").await;
    let said = ran.failed(8);
    assert!(said.starts_with("ztl: rate_limited: so so "), "{said}");
    assert!(said.contains('…'), "{said}");
    assert!(
        said.contains("It may have been done: check first"),
        "{said}"
    );
    assert!(said.len() < 1300, "{said}");
    let server = Fake::start(|_, before| match before {
        0 => error(503, "unavailable", "it is away", None),
        _ => {
            let wait = [(header::RETRY_AFTER, "600")];
            (wait, error(429, "rate_limited", "so", None)).into_response()
        }
    })
    .await;
    let ran = Home::with_token(&server)
        .run("groups create --name x -o json")
        .await;
    let said: Value = serde_json::from_str(ran.failed(8)).unwrap();
    assert_eq!(said["code"], "rate_limited");
}

/// Something between the two has sent it again. The exit code is its own, so that no script repeats it.
#[tokio::test]
async fn a_change_that_was_done_before_says_what_it_made() {
    let answer = |made: &'static str| move |_: &_, _| json(409, &done_before(made));
    // Of a server that is newer than this program.
    for (made, end) in [
        (
            PAGE,
            "Do not repeat it: it is about the page 0192a000-0000-7000-8000-00000000000a\n",
        ),
        (r#"{"kind":"robot","robot_id":7}"#, "Do not repeat it\n"),
        ("null", "Do not repeat it\n"),
    ] {
        let server = Fake::start(answer(made)).await;
        let home = Home::with_token(&server);
        let ran = home.run(&format!("pages trash {ID}")).await;
        let said = ran.failed(10);
        assert_eq!(
            said,
            format!("ztl: already_done: this was done already. {end}")
        );
        assert_eq!(server.seen().len(), 1);
    }
}
