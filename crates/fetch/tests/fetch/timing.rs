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
    ("http://nobody.example.org/", Failure::NoSuchName),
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

/// Addresses that a list opens, in a network where the asker has a name of their own for them.
const OPENED: [&str; 3] = ["10.0.0.5", "10.0.0.6", "10.0.0.7"];

/// `own.example.org` leads to the first `addresses` of [`OPENED`], after `slow`. Nothing listens there.
fn opened(addresses: usize, slow: Duration, is_silent: bool) -> Internet {
    let internet = Internet::new();
    let found: Vec<IpAddr> = OPENED[..addresses].iter().map(|it| ip(it)).collect();
    internet.name("own.example.org", &[&found]);
    internet.slow_name("own.example.org", slow);
    if is_silent {
        for address in found {
            internet.silence(SocketAddr::new(address, 80));
        }
    }
    internet
}

/// **Where nobody answers at all, a step ends at the same moment as where a machine says that nothing listens.**
/// With a range in the list somebody could otherwise tell a machine with a shut port from an address that nobody
/// has, by a name of their own with slow name servers or with several addresses.
#[tokio::test(start_paused = true)]
async fn silence_takes_as_long_as_a_refusal() {
    let slow = Duration::from_millis(3500);
    for (link_to, addresses, slow) in [
        ("http://10.0.0.5/", 1, Duration::ZERO),
        ("http://own.example.org/", 1, Duration::ZERO),
        ("http://own.example.org/", 1, slow),
        ("http://own.example.org/", 2, Duration::ZERO),
        ("http://own.example.org/", 2, slow),
        ("http://own.example.org/", 3, Duration::ZERO),
        ("http://own.example.org/", 3, slow),
    ] {
        for is_silent in [false, true] {
            let internet = opened(addresses, slow, is_silent);
            let fetcher = fetcher(&internet, plain("10.0.0.0/8"));
            let meter = Meter::default();
            let about = format!("{link_to}, {addresses} after {slow:?}, silent: {is_silent}");
            let began = Instant::now();
            let page = fetcher.page(link(link_to), &meter).await;
            assert_eq!(page.err(), Some(Failure::NotReached), "{about}");
            assert_eq!(tenths(began.elapsed()), tenths(STEP_TIME), "{about}");
            let began = Instant::now();
            let picture = fetcher.picture(link(link_to), &meter).await;
            assert_eq!(picture.err(), Some(Failure::NotReached), "{about}");
            assert_eq!(tenths(began.elapsed()), tenths(STEP_TIME), "{about}");
            // Each address had its turn, for the page and for the picture.
            assert_eq!(internet.connected().len(), 2 * addresses, "{about}");
        }
    }
}

/// An address that never answers does not take the turn of the next one.
#[tokio::test(start_paused = true)]
async fn the_address_behind_a_silent_one_is_reached() {
    let internet = opened(2, Duration::ZERO, false);
    internet.silence(at(OPENED[0], 80));
    internet.site(at(OPENED[1], 80), |_: &str| titled("Behind"));
    let began = Instant::now();
    let found = page(&internet, plain("10.0.0.0/8"), "http://own.example.org/").await;
    assert_eq!(title(&found.unwrap()).as_deref(), Some("Behind"));
    assert_eq!(began.elapsed(), STEP_TIME / 2);
}
