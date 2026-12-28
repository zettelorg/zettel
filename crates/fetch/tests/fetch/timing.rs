//! How long a step takes that comes to nothing. Whoever asks for a preview sees when it is done, and must not learn
//! from that what is in the network of the server.

use std::time::Duration;

use tokio::time::Instant;
use zettel_fetch::STEP_TIME;

use crate::support::*;

/// Where a step can end without an answer, each with the failure that the admin's log has for it. Nobody is
/// connected to for any but the last, where nobody listens.
const DEAD_ENDS: [(&str, Failure); 10] = [
    // A name that leads into the network of the server.
    ("http://inside.example.org/", Failure::NotAllowed),
    // The same, with name servers of its own that take their time, as a name does whose owner wants to measure.
    ("http://slow.example.org/", Failure::NotAllowed),
    // One whose name servers never answer.
    ("http://silent.example.org/", Failure::NotReached),
    ("http://nobody.example.org/", Failure::NotReached),
    // A name of the server's own network: nobody is asked about it.
    ("http://db/", Failure::NotAllowed),
    ("http://10.0.0.1/", Failure::NotAllowed),
    (
        "http://169.254.169.254/latest/meta-data/",
        Failure::NotAllowed,
    ),
    ("http://example.org:6379/", Failure::Unsuitable),
    ("ftp://example.org/", Failure::Unsuitable),
    ("http://closed.example.org/", Failure::NotReached),
];

/// What `example.org` waits before it sends anybody on.
const SLOW_SITE: Duration = Duration::from_secs(3);

/// `example.org` takes three seconds to send everybody on to `to`.
fn internet(to: &str) -> Internet {
    let internet = Internet::new();
    internet.name("example.org", &[&[ip(SITE)]]);
    internet.name("inside.example.org", &[&[ip("10.0.0.1")]]);
    internet.name("slow.example.org", &[&[ip("192.168.1.1")]]);
    internet.slow_name("slow.example.org", Duration::from_millis(2500));
    internet.name("silent.example.org", &[&[ip(SITE)]]);
    internet.slow_name("silent.example.org", Duration::from_secs(3600));
    internet.name("closed.example.org", &[&[ip(OTHER)]]);
    let first = format!("HTTP/1.1 302 Found\r\nlocation: {to}\r\nx: ").into_bytes();
    let reply = move |_: &str| Reply::Endless(first.clone(), b"\r\n\r\n".to_vec(), SLOW_SITE);
    internet.site(at(SITE, 80), reply);
    internet
}

/// Tenths of a second. The clock of the test stands still but for what the fetcher waits, so nothing else is in it.
fn tenths(time: Duration) -> u128 {
    (time.as_millis() + 50) / 100
}

/// **A step that comes to nothing ends [`STEP_TIME`] after it began, whatever the reason**, wherever it stands: as
/// the address that was asked for, after a site has sent the server on, and the same for the picture of a page.
#[tokio::test(start_paused = true)]
async fn every_dead_end_takes_the_same_time() {
    for (to, expected) in DEAD_ENDS {
        let internet = internet(to);
        let fetcher = fetcher(&internet, plain(""));
        let meter = Meter::default();
        for (first, before) in [(to, Duration::ZERO), ("http://example.org/", SLOW_SITE)] {
            let began = Instant::now();
            let page = fetcher.page(link(first), &meter).await;
            assert_eq!(page.err(), Some(expected), "{first} to {to}");
            assert_eq!(
                tenths(began.elapsed()),
                tenths(before + STEP_TIME),
                "{first} to {to}"
            );
            // A page names its picture, and the server goes there with a time limit of its own.
            let began = Instant::now();
            let picture = fetcher.picture(link(first), &meter).await;
            assert_eq!(picture.err(), Some(expected), "the picture {first} to {to}");
            assert_eq!(
                tenths(began.elapsed()),
                tenths(before + STEP_TIME),
                "the picture {first} to {to}"
            );
        }
        let connected = internet.connected();
        assert!(
            connected
                .iter()
                .all(|it| [at(SITE, 80), at(OTHER, 80)].contains(it)),
            "{to}: {connected:?}"
        );
    }
}

/// Where the time of a whole page ends first, that is what ends it, for every reason alike.
#[tokio::test(start_paused = true)]
async fn a_dead_end_late_in_a_page_ends_with_the_page() {
    for (to, _) in DEAD_ENDS {
        let internet = Internet::new();
        internet.name("example.org", &[&[ip(SITE)]]);
        internet.name("inside.example.org", &[&[ip("10.0.0.1")]]);
        let first = format!("HTTP/1.1 302 Found\r\nlocation: {to}\r\nx: ").into_bytes();
        let seven = Duration::from_secs(7);
        let reply = move |_: &str| Reply::Endless(first.clone(), b"\r\n\r\n".to_vec(), seven);
        internet.site(at(SITE, 80), reply);
        let began = Instant::now();
        let found = page(&internet, plain(""), "http://example.org/").await;
        assert_eq!(found.err(), Some(Failure::TooSlow), "{to}");
        assert_eq!(tenths(began.elapsed()), 100, "{to}");
    }
}
