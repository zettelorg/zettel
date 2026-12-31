//! On a clock that stands still but for the pauses.

use reqwest::Method;
use zettel_api::ChangeKey;
use zettel_test_support::passes;

use super::*;

const SECOND: Duration = Duration::from_secs(1);

fn seconds(pauses: &[f32]) -> Vec<Duration> {
    let pauses = pauses.iter();
    pauses
        .map(|pause| Duration::from_secs_f32(*pause))
        .collect()
}

fn named() -> Repeat {
    Repeat::Named(ChangeKey::generate())
}

fn never() -> Repeat {
    Repeat::of_unknown(&Method::POST)
}

fn errand(repeat: Repeat, waits: Waits) -> Errand<'static> {
    let address = "notes";
    Errand {
        repeat,
        waits,
        address,
    }
}

fn person(repeat: Repeat) -> Patience {
    Patience::new(errand(repeat, Waits::Person))
}

/// The pauses when every try ends like this.
fn pauses(repeat: Repeat, last: impl Fn() -> Last<()>) -> Vec<Duration> {
    let mut patience = person(repeat);
    std::iter::from_fn(|| patience.after(&last())).collect()
}

fn away() -> Last<()> {
    Last::Refused(reply(503, Some("unavailable")))
}

/// Refused for coming too fast, with a wait of so many seconds.
fn too_fast(seconds: u64) -> Last<()> {
    let mut reply = reply(429, Some("rate_limited"));
    reply.headers.insert(header::RETRY_AFTER, seconds.into());
    Last::Refused(reply)
}

fn reply(status: u16, code: Option<&str>) -> Reply {
    let body = code.map_or_else(
        || "<html>".to_owned(),
        |code| format!(r#"{{"code":"{code}","message":"no","field":null}}"#),
    );
    Reply {
        status: StatusCode::from_u16(status).unwrap(),
        headers: HeaderMap::new(),
        body: body.into_bytes(),
    }
}

fn failed(loss: Loss) -> ClientError {
    let (address, why) = (String::new(), String::new());
    ClientError::Unreachable { address, why, loss }
}

type Try = Result<Result<(), Reply>, ClientError>;

/// How it ends when the tries end like this, one after the other. The status of the last answer, and what the tries
/// before may have done. Every try that is given has to be made.
async fn ends(repeat: Repeat, tries: Vec<Try>) -> (Result<(), Option<u16>>, Earlier) {
    let mut tries = tries.into_iter();
    let once = || std::future::ready(tries.next().unwrap());
    let End { last, earlier } = patiently(errand(repeat, Waits::Person), once).await;
    assert_eq!(tries.count(), 0, "it gave up too early");
    let last = match last {
        Last::Answered(()) => Ok(()),
        Last::Refused(reply) => Err(Some(reply.status.as_u16())),
        Last::Failed(_) => Err(None),
    };
    (last, earlier)
}

#[tokio::test(start_paused = true)]
async fn it_waits_longer_each_time_but_not_for_ever() {
    let own = seconds(&[0.5, 1.0, 2.0, 4.0, 8.0, 8.0]);
    for repeat in [Repeat::Reads, named()] {
        assert_eq!(pauses(repeat, away), own);
    }
    // At least as long as the server asks for.
    let after_two = seconds(&[2.0, 2.0, 2.0, 4.0, 8.0, 8.0]);
    assert_eq!(pauses(named(), || too_fast(2)), after_two);
    // A server that asks for no pause at all does not get one request after the other.
    assert_eq!(pauses(never(), || too_fast(0)), own);
    assert_eq!(pauses(never(), || too_fast(12)), [12 * SECOND; 2]);
    for long in [31, u64::MAX] {
        assert_eq!(pauses(named(), || too_fast(long)).len(), 0);
    }
}

/// How long it takes when every try is answered after so many seconds that the server cannot say.
async fn takes(waits: Waits, each: u64) -> (Duration, usize) {
    let (began, mut tries) = (Instant::now(), 0);
    let once = || {
        tries += 1;
        async move {
            passes(Duration::from_secs(each)).await;
            Ok::<Result<(), _>, _>(Err(reply(504, Some("outcome_unknown"))))
        }
    };
    let end = patiently(errand(named(), waits), once).await;
    assert_eq!(end.earlier, Earlier::Perhaps);
    (began.elapsed(), tries)
}

/// A server that gives up after half a minute is asked again, and what is said about the time is true.
#[tokio::test(start_paused = true)]
async fn all_tries_together_take_as_long_as_is_said_and_no_longer() {
    assert_eq!(takes(Waits::Person, 30).await, (90 * SECOND, 3));
    // Many clients give up after a minute.
    assert_eq!(takes(Waits::AiClient, 35).await, (50 * SECOND, 2));
    for each in [0, 1, 7, 20, 35] {
        for waits in [Waits::Person, Waits::AiClient] {
            let (took, tries) = takes(waits, each).await;
            assert!(
                waits.total().is_none_or(|total| took <= total) && tries > 1,
                "{waits:?} {each}: {took:?}"
            );
        }
    }
}

/// Whoever ends it with Ctrl-C has nobody left who could tell them.
#[tokio::test(start_paused = true)]
async fn a_person_knows_that_it_may_be_done_before_they_wait() {
    let mut change = person(named());
    change.after(&too_fast(0));
    assert_eq!(change.remark(), None);
    change.after(&away());
    let said = change.remark().unwrap();
    assert!(
        said.contains("may have been done") && said.contains("90 seconds"),
        "{said}"
    );
    change.after(&away());
    assert_eq!(change.remark(), None, "once is enough");

    let mut read = person(Repeat::Reads);
    let said: Vec<_> = std::iter::from_fn(|| read.after(&away()).map(|_| read.remark())).collect();
    let said: Vec<_> = said.into_iter().flatten().collect();
    let [only] = said.as_slice() else {
        panic!("{said:?}");
    };
    assert!(!only.contains("may have been done"), "{only}");
}

#[test]
fn it_reads_how_long_the_server_asks_for() {
    let asks = |value: &str| {
        let headers = HeaderMap::from_iter([(header::RETRY_AFTER, value.parse().unwrap())]);
        asked(&headers)
    };
    assert_eq!(asks("2"), Some(2 * SECOND));
    assert_eq!(asks("Wed, 21 Oct 2026 07:28:00 GMT"), None);
    assert_eq!(asked(&HeaderMap::new()), None);
}

#[test]
fn an_answer_says_whether_another_try_can_help() {
    for (status, code, want) in [
        (503, Some("unavailable"), Trouble::Unclear),
        (504, Some("outcome_unknown"), Trouble::Unclear),
        (502, None, Trouble::Unclear),
        (503, None, Trouble::Unclear),
        (504, None, Trouble::Unclear),
        (429, Some("rate_limited"), Trouble::TooFast),
        (429, None, Trouble::TooFast),
        (500, Some("internal"), Trouble::Final),
        (500, None, Trouble::Final),
        (409, Some("already_done"), Trouble::Final),
        (400, Some("bad_request"), Trouble::Final),
        (401, Some("unauthenticated"), Trouble::Final),
        (404, None, Trouble::Final),
    ] {
        let last = Last::<()>::Refused(reply(status, code));
        assert_eq!(Trouble::of(&last), want, "{status} {code:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_change_that_nobody_can_tell_from_another_is_not_sent_again() {
    for loss in [
        Loss::NotSent,
        Loss::NoConnection,
        Loss::Broke,
        Loss::TookTooLong,
    ] {
        let last = || Last::Failed(failed(loss));
        assert_eq!(pauses(never(), last).len(), 0, "{loss:?}");
    }
    for status in [500, 502, 503, 504] {
        let last = || Last::Refused(reply(status, None));
        assert_eq!(pauses(never(), last).len(), 0, "{status}");
    }
    assert_eq!(pauses(never(), away).len(), 0);
    // What came too fast did nothing.
    assert_ne!(pauses(never(), || too_fast(1)).len(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_server_that_was_there_may_come_back() {
    for (repeat, earlier) in [
        (Repeat::Reads, Earlier::Nothing),
        (named(), Earlier::Perhaps),
    ] {
        let no_connection = || Last::Failed(failed(Loss::NoConnection));
        assert_eq!(pauses(repeat, no_connection).len(), 0);
        // It was there, went away, and the proxy before it noticed.
        let tries = vec![
            Err(failed(Loss::Broke)),
            Err(failed(Loss::NoConnection)),
            Ok(Err(reply(502, None))),
            Ok(Err(reply(503, None))),
            Ok(Ok(())),
        ];
        assert_eq!(ends(repeat, tries).await, (Ok(()), earlier));
    }
}

#[tokio::test(start_paused = true)]
async fn it_knows_what_the_tries_before_may_have_done() {
    let done = || Ok(Err(reply(409, Some("already_done"))));
    let lost = || Err(failed(Loss::Broke));
    let refused = |status, code| Ok(Err(reply(status, code)));
    for (repeat, first, earlier) in [
        (named(), lost(), Earlier::Perhaps),
        (named(), refused(503, Some("unavailable")), Earlier::Perhaps),
        (
            named(),
            refused(504, Some("outcome_unknown")),
            Earlier::Perhaps,
        ),
        (named(), refused(502, None), Earlier::Perhaps),
        (
            named(),
            refused(429, Some("rate_limited")),
            Earlier::Nothing,
        ),
        (Repeat::Reads, lost(), Earlier::Nothing),
    ] {
        let ended = ends(repeat, vec![first, done()]).await;
        assert_eq!(ended, (Err(Some(409)), earlier));
    }
    let ended = ends(named(), vec![done()]).await;
    assert_eq!(ended, (Err(Some(409)), Earlier::Nothing));
}

/// A file is as long on its way the second time as the first.
#[tokio::test(start_paused = true)]
async fn a_file_that_is_sent_again_has_all_the_time_that_it_takes() {
    for (waits, arrives) in [(Waits::Upload, true), (Waits::Person, false)] {
        let mut tries = 0;
        let once = || {
            tries += 1;
            let is_first = tries == 1;
            async move {
                if is_first {
                    return Ok(Err(reply(429, Some("rate_limited"))));
                }
                tokio::time::sleep(600 * SECOND).await;
                Ok(Ok(()))
            }
        };
        let End { last, .. } = patiently(errand(named(), waits), once).await;
        assert_eq!(matches!(last, Last::Answered(())), arrives, "{waits:?}");
    }
}
