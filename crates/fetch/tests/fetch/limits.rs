//! Sites that take more than they may.

use std::time::Duration;

use tokio::time::Instant;

use crate::support::*;

const MIB: usize = 1 << 20;

fn answering(reply: impl Fn(&str) -> Reply + Send + Sync + 'static) -> Internet {
    let internet = Internet::new();
    internet.name("example.org", &[&[ip(SITE)]]);
    internet.site(at(SITE, 80), reply);
    internet
}

const HEAD: &[u8] = b"HTTP/1.1 200 OK\r\ncontent-type: text/html\r\n\r\n<title>x</title>";

#[tokio::test(start_paused = true)]
async fn a_page_that_never_ends_ends() {
    let second = Duration::from_secs(1);
    for reply in [
        // A letter now and then, for ever.
        Reply::Endless(HEAD.to_vec(), b" ".to_vec(), second),
        // The same in the headers.
        Reply::Endless(b"HTTP/1.1 200 OK\r\nx: ".to_vec(), b"y".to_vec(), second),
        // The same before them.
        Reply::Endless(
            Vec::new(),
            b"HTTP/1.1 100 Continue\r\n\r\n".to_vec(),
            second,
        ),
        Reply::Silence,
    ] {
        let internet = answering(move |_| reply.clone());
        let began = Instant::now();
        let found = page(&internet, plain(""), "http://example.org/").await;
        assert_eq!(found.err(), Some(Failure::TooSlow));
        assert!(
            began.elapsed() <= Duration::from_secs(10),
            "{:?}",
            began.elapsed()
        );
    }
}

/// All steps together have the time of one page.
#[tokio::test(start_paused = true)]
async fn redirects_give_no_more_time() {
    let slowly = b"HTTP/1.1 302 Found\r\nlocation: /\r\nx: ".to_vec();
    let internet = answering(move |_| {
        // It ends after three seconds, each time.
        Reply::Endless(slowly.clone(), b"\r\n\r\n".to_vec(), Duration::from_secs(3))
    });
    let began = Instant::now();
    let found = page(&internet, plain(""), "http://example.org/").await;
    assert_eq!(found.err(), Some(Failure::TooSlow));
    assert!(began.elapsed() <= Duration::from_secs(10));
}

#[tokio::test(start_paused = true)]
async fn a_page_is_read_up_to_its_limit() {
    let with_title_after = |bytes: usize| {
        move |_: &str| {
            let filler = " ".repeat(bytes);
            Reply::html(&format!("<head>{filler}<title>Late</title></head>"))
        }
    };
    let internet = answering(with_title_after(2 * MIB - 100));
    let found = page(&internet, plain(""), "http://example.org/")
        .await
        .unwrap();
    assert_eq!(title(&found).as_deref(), Some("Late"));
    let internet = answering(with_title_after(2 * MIB));
    let found = page(&internet, plain(""), "http://example.org/").await;
    assert_eq!(found.err(), Some(Failure::TooLarge));
}

/// Nobody has to say how much comes, and nothing is read that is not needed.
#[tokio::test(start_paused = true)]
async fn an_endless_flood_is_cut_off() {
    let flood = |head: &[u8]| Reply::Endless(head.to_vec(), vec![b' '; 64 * 1024], Duration::ZERO);
    let meter = Meter::default();
    let internet = answering(move |_| flood(HEAD));
    let found = fetcher(&internet, plain(""))
        .page(link("http://example.org/"), &meter)
        .await;
    assert_eq!(found.err(), Some(Failure::TooLarge));
    assert!(meter.bytes() < 3 * MIB as u64, "{}", meter.bytes());

    let meter = Meter::default();
    let internet = answering(move |_| flood(&[HEAD, b"</head>"].concat()));
    let found = fetcher(&internet, plain(""))
        .page(link("http://example.org/"), &meter)
        .await;
    assert_eq!(title(&found.unwrap()).as_deref(), Some("x"));
    assert!(meter.bytes() < MIB as u64, "{}", meter.bytes());

    let meter = Meter::default();
    let internet = answering(move |_| flood(b"HTTP/1.1 200 OK\r\n\r\n"));
    let picture = "http://example.org/a.png".parse().unwrap();
    let found = fetcher(&internet, plain("")).picture(picture, &meter).await;
    assert_eq!(found.err(), Some(Failure::TooLarge));
    assert!(meter.bytes() < 4 * MIB as u64, "{}", meter.bytes());
}

#[tokio::test(start_paused = true)]
async fn too_many_headers_are_no_answer() {
    let one_long = format!("x: {}\r\n", "y".repeat(200 * 1024));
    for headers in [one_long, "x: y\r\n".repeat(200)] {
        let answer = format!("HTTP/1.1 200 OK\r\n{headers}\r\n<title>x</title>");
        let internet = answering(move |_| Reply::Bytes(answer.clone().into_bytes()));
        let found = page(&internet, plain(""), "http://example.org/").await;
        assert_eq!(found.err(), Some(Failure::NotReached));
    }
}

/// A few bytes could become very many, so nothing is unpacked.
#[tokio::test(start_paused = true)]
async fn a_packed_answer_is_not_read() {
    let answer =
        b"HTTP/1.1 200 OK\r\ncontent-type: text/html\r\ncontent-encoding: gzip\r\n\r\n\x1f\x8b";
    let internet = answering(|_| Reply::Bytes(answer.to_vec()));
    let found = page(&internet, plain(""), "http://example.org/").await;
    assert_eq!(found.err(), Some(Failure::NotThere));
}

#[tokio::test(start_paused = true)]
async fn what_is_no_page_is_none() {
    for (reply, expected) in [
        (Reply::ok("image/png", "x"), Failure::NotThere),
        (Reply::ok("application/json", "{}"), Failure::NotThere),
        (
            Reply::Bytes(b"HTTP/1.1 404 Not Found\r\ncontent-type: text/html\r\n\r\n".to_vec()),
            Failure::Answered(404),
        ),
        (
            Reply::Bytes(b"HTTP/1.1 302 Found\r\n\r\n".to_vec()),
            Failure::NotThere,
        ),
        (
            Reply::Bytes(b"220 mail ESMTP\r\n".to_vec()),
            Failure::NotReached,
        ),
        (Reply::Bytes(Vec::new()), Failure::NotReached),
    ] {
        let internet = answering(move |_| reply.clone());
        let found = page(&internet, plain(""), "http://example.org/").await;
        assert_eq!(found.err(), Some(expected));
    }
}
