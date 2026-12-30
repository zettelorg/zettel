use std::collections::BTreeSet;

use axum::http::Request;
use serde_json::{Value, json};
use zettel_api::{ChangeKey, TokenScope};

use super::*;
use crate::testing::{FakeApi, First, Got, caller, catalog_of_the_api, run, run_from};
use crate::tools::Tools;

const PAGE: &str = "00000000-0000-7000-8000-000000000001";

fn refusal(status: u16, code: &str) -> First {
    let refusal = json!({ "code": code, "message": "x", "field": null, "made": null });
    First::Answers(status, refusal)
}

fn away() -> First {
    refusal(503, "unavailable")
}

fn unknown() -> First {
    refusal(504, "outcome_unknown")
}

/// Calls a tool that changes something at an API that first does this.
async fn change(first: Vec<First>) -> (Result<Value, Failure>, Vec<Got>) {
    let fake = FakeApi::default().first(first);
    let told = change_at(&fake).await;
    (told, fake.got())
}

async fn change_at(fake: &FakeApi) -> Result<Value, Failure> {
    let tools = Tools::read(&catalog_of_the_api()).unwrap();
    let call = ("trash_pages", json!({ "page_ids": [PAGE] }));
    run(&tools, call, &caller(TokenScope::Write), fake).await
}

fn keys(got: &[Got]) -> BTreeSet<String> {
    let keys = got.iter().map(|it| it.headers["change-key"].to_str());
    keys.map(|key| key.unwrap().to_owned()).collect()
}

/// The same request goes out again under the same name, so it is made once whatever became of the others.
#[tokio::test(start_paused = true)]
async fn a_change_is_sent_again_until_it_is_settled() {
    let done = json!({ "done": true });
    for (first, tries) in [
        (vec![], 1),
        (vec![away()], 2),
        (vec![away(), unknown(), away()], 4),
    ] {
        let (told, got) = change(first).await;
        assert_eq!(told.unwrap(), done);
        assert_eq!(got.len(), tries);
        assert_eq!(keys(&got).len(), 1, "{got:?}");
        // One line in the list of what programs changed is for all of them.
        let is_same = |it: &Got| it.route == got[0].route && it.by == got[0].by;
        assert!(got.iter().all(is_same), "{got:?}");
    }
    // Two calls are two changes.
    let mut both = change(vec![]).await.1;
    both.extend(change(vec![]).await.1);
    assert_eq!(keys(&both).len(), 2);
    assert_ne!(both[0].by, both[1].by);
}

/// What the first request was answered is gone, and the change is there.
#[tokio::test(start_paused = true)]
async fn what_an_earlier_try_has_made_is_done() {
    let before = |made: Value| {
        let told = json!({ "code": "already_done", "message": "x", "field": null, "made": made });
        First::Answers(409, told)
    };
    let page = json!({ "kind": "page", "page_id": PAGE });
    let told = change(vec![unknown(), before(page.clone())]).await.0;
    let told = told.unwrap();
    assert_eq!((&told["done"], &told["made"]), (&json!(true), &page));
    let told = change(vec![unknown(), before(Value::Null)]).await.0;
    let told = told.unwrap();
    assert_eq!((&told["done"], told.get("made")), (&json!(true), None));

    // The same for a client that names its message and sends it again by itself.
    let key = ChangeKey::generate().0.to_string();
    let outer = Request::post("/api/mcp").header("change-key", &key);
    let (outer, ()) = outer.body(()).unwrap().into_parts();
    let tools = Tools::read(&catalog_of_the_api()).unwrap();
    let fake = FakeApi::default().first([before(page.clone())]);
    let call = ("trash_pages", json!({ "page_ids": [PAGE] }));
    let told = run_from(&tools, call, &caller(TokenScope::Write), &fake, &outer).await;
    assert_eq!(told.unwrap()["made"], page);
    assert_eq!(keys(&fake.got()), BTreeSet::from([key]));
}

#[tokio::test(start_paused = true)]
async fn what_is_settled_is_not_sent_again() {
    for (status, code) in [
        (409, "conflict"),
        (403, "forbidden"),
        (429, "rate_limited"),
        (500, "internal"),
    ] {
        let (told, got) = change(vec![refusal(status, code)]).await;
        assert_eq!((told.unwrap_err().code(), got.len()), (code, 1));
    }
    // What only reads has no name, and a model asks again by itself.
    let tools = Tools::read(&catalog_of_the_api()).unwrap();
    let fake = FakeApi::default().first([away()]);
    let call = ("list_groups", json!({}));
    let told = run(&tools, call, &caller(TokenScope::Read), &fake).await;
    assert_eq!(told.unwrap_err().code(), "unavailable");
    let got = fake.got();
    assert_eq!(got.len(), 1);
    assert!(!got[0].headers.contains_key("change-key"));
}

/// A model that hears that nothing was changed calls again, and then it is there twice. So no later try takes back that
/// nobody knows.
#[tokio::test(start_paused = true)]
async fn what_nobody_knows_stays_unknown_until_the_change_is_there() {
    let mut and_away = vec![unknown()];
    and_away.extend(vec![away(); PAUSES.len()]);
    let mut late = vec![away(), unknown()];
    late.extend(vec![away(); PAUSES.len() - 1]);
    for (first, tries) in [
        (and_away, PAUSES.len() + 1),
        (late, PAUSES.len() + 1),
        (vec![unknown(); 20], PAUSES.len() + 1),
        (vec![unknown(), refusal(429, "page_busy")], 2),
        (vec![unknown(), refusal(429, "rate_limited")], 2),
        (vec![unknown(), refusal(500, "internal")], 2),
        (vec![unknown(), refusal(404, "not_found")], 2),
        (vec![unknown(), away(), refusal(409, "conflict")], 3),
    ] {
        let (told, got) = change(first).await;
        assert_eq!(told.unwrap_err().code(), "outcome_unknown", "{got:?}");
        assert_eq!(got.len(), tries);
        assert_eq!(keys(&got).len(), 1);
    }
    // Without such a try, the last answer says all there is.
    let told = change(vec![away(), refusal(429, "page_busy")]).await.0;
    assert_eq!(told.unwrap_err().code(), "page_busy");
}

/// It makes nothing any more, and cuts off whoever waits for longer than a moment.
#[tokio::test(start_paused = true)]
async fn a_server_that_stops_is_not_asked_again() {
    for (first, code) in [(away(), "unavailable"), (unknown(), "outcome_unknown")] {
        let fake = FakeApi::default().first([first]);
        let began = Instant::now();
        // The clock stands still for as long as somebody has something to do. So this is in the pause.
        let stop = async {
            while fake.got().is_empty() {
                tokio::task::yield_now().await;
            }
            fake.stopping.cancel();
        };
        let (told, ()) = tokio::join!(change_at(&fake), stop);
        assert_eq!(told.unwrap_err().code(), code);
        assert_eq!((fake.got().len(), began.elapsed()), (1, Duration::ZERO));
    }
}

/// Whoever waits for the answer has some seconds more than this.
#[tokio::test(start_paused = true)]
async fn nobody_waits_longer_than_there_is_time() {
    let began = Instant::now();
    let (told, got) = change(vec![away(); 20]).await;
    assert_eq!(told.unwrap_err().code(), "unavailable");
    assert_eq!(got.len(), PAUSES.len() + 1);
    assert!(began.elapsed() < MOST_TIME);

    // A new try that has no answer in time may still make the change.
    let began = Instant::now();
    let (told, got) = change(vec![away(), First::Hangs]).await;
    assert_eq!(told.unwrap_err().code(), "outcome_unknown");
    assert_eq!((got.len(), began.elapsed()), (2, MOST_TIME));
}

/// Whoever looks for a file that is still coming finds nothing. So the model is told to wait for it, in words that it can
/// follow at once.
#[tokio::test(start_paused = true)]
async fn a_file_that_is_still_coming_is_waited_for_by_the_same_call() {
    let tools = Tools::read(&catalog_of_the_api()).unwrap();
    let caller = caller(TokenScope::Write);
    let by_address = json!({ "page_id": PAGE, "url": "https://example.org/film.mp4" });
    let by_content = json!({ "page_id": PAGE, "name": "a.txt", "content": "aGk=" });
    for (arguments, words) in [
        (by_address, "call again with the same arguments"),
        (by_content, "look before you try again"),
    ] {
        let fake = FakeApi::default().first([First::Hangs]);
        let told = run(&tools, ("upload_file", arguments), &caller, &fake).await;
        let body = told.unwrap_err().into_body();
        assert_eq!(body["code"], "outcome_unknown");
        let message = body["message"].as_str().unwrap();
        assert!(message.contains(words), "{message}");
    }
}

/// Whoever waits keeps a place among the programs of the account. So the model hears at once what the server says, and asks
/// again itself.
#[tokio::test(start_paused = true)]
async fn a_file_that_the_server_goes_on_to_fetch_is_not_asked_for_again_from_here() {
    let tools = Tools::read(&catalog_of_the_api()).unwrap();
    let caller = caller(TokenScope::Write);
    let ask = async |tool: &'static str, arguments: Value| {
        let fake = FakeApi::default().first([unknown()]);
        let told = run(&tools, (tool, arguments), &caller, &fake).await;
        (told.map_err(Failure::into_body), fake.got().len())
    };
    let film = json!({ "url": "https://example.org/film.mp4" });
    let sent = json!({ "name": "a.txt", "content": "aGk=" });
    let with = |file: &Value, rest: Value| {
        let mut all = file.as_object().unwrap().clone();
        all.extend(rest.as_object().unwrap().clone());
        Value::Object(all)
    };
    let write = |file: &Value| json!({ "page_id": PAGE, "files": [file] });
    let make = |file: &Value| json!({ "title": "Trip", "parent_page_id": PAGE, "files": [file] });
    for (tool, by_address, by_content) in [
        (
            "upload_file",
            with(&film, json!({ "page_id": PAGE })),
            with(&sent, json!({ "page_id": PAGE })),
        ),
        ("write_page", write(&film), write(&sent)),
        ("create_page", make(&film), make(&sent)),
    ] {
        let (told, tries) = ask(tool, by_address).await;
        let told = told.unwrap_err();
        assert_eq!(
            (&told["code"], &told["message"]),
            (&json!("outcome_unknown"), &json!("x"))
        );
        assert_eq!(tries, 1, "{tool}");
        let (told, tries) = ask(tool, by_content).await;
        assert!(told.is_ok(), "{tool}: {told:?}");
        assert_eq!(tries, 2, "{tool}");
    }
}

/// Nobody knows whether the text was written when the time is up, so whoever looks before the next call does not write it twice.
#[tokio::test(start_paused = true)]
async fn a_text_that_waited_for_a_file_may_be_written_when_the_time_is_up() {
    let tools = Tools::read(&catalog_of_the_api()).unwrap();
    let caller = caller(TokenScope::Write);
    let fake = FakeApi::default().first([First::Hangs]);
    let files = json!([{ "url": "https://example.org/film.mp4" }]);
    let call = ("write_page", json!({ "page_id": PAGE, "files": files }));
    let told = run(&tools, call, &caller, &fake).await;
    let body = told.unwrap_err().into_body();
    let message = body["message"].as_str().unwrap();
    assert!(message.contains("look before you try again"), "{message}");
}
