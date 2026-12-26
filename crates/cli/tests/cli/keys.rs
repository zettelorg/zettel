//! The key that names each change, and what is said when a change with that key was made before.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::http::header;
use axum::response::IntoResponse as _;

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

/// Something between the two has sent it again. The exit code is its own, so that no script repeats it.
#[tokio::test]
async fn a_change_that_was_done_before_says_what_it_made() {
    let answer = |made: &'static str| {
        move |_: &_, _| {
            let body = format!(
                r#"{{"code":"already_done","message":"this was done already","field":null,"made":{made}}}"#
            );
            json(409, &body)
        }
    };
    let page = r#"{"kind":"page","page_id":"0192a000-0000-7000-8000-00000000000a"}"#;
    // Of a server that is newer than this program.
    for (made, end) in [
        (
            page,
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
