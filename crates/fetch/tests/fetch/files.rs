//! Files, which are of any size and come as fast as the other server sends them.

use std::time::Duration;

use tokio::time::Instant;
use zettel_fetch::{Download, Length};

use crate::support::*;

fn answering(reply: impl Fn(&str) -> Reply + Send + Sync + 'static) -> Internet {
    let internet = Internet::new();
    internet.name("example.org", &[&[ip(SITE)]]);
    internet.site(at(SITE, 80), reply);
    internet
}

async fn file(internet: &Internet, address: &str) -> Result<Download, Failure> {
    fetcher(internet, plain("")).file(link(address)).await
}

/// All that comes, until it ends or fails.
async fn bytes(mut file: Download) -> (Vec<u8>, Result<(), Failure>) {
    let mut all = Vec::new();
    loop {
        match file.next().await {
            Ok(Some(piece)) => all.extend_from_slice(&piece),
            Ok(None) => return (all, Ok(())),
            Err(failure) => return (all, Err(failure)),
        }
    }
}

/// Far more than a page or a picture may have, and of a kind that neither is.
#[tokio::test(start_paused = true)]
async fn a_file_of_any_kind_and_size_comes_whole() {
    let content: Vec<u8> = (0_u32..2_000_000).flat_map(u32::to_le_bytes).collect();
    let sent = content.clone();
    let internet = answering(move |_| Reply::ok("application/zip", &sent));
    let found = file(&internet, "http://example.org/a/plan.zip")
        .await
        .unwrap();
    assert_eq!(found.length(), Length::Said(8_000_000));
    assert_eq!(found.kind(), Some("application/zip"));
    assert_eq!(found.disposition(), None);
    assert_eq!(bytes(found).await, (content, Ok(())));
    let request = internet.requests().remove(0);
    assert!(request.contains("accept: */*"), "{request}");
}

/// The address that answered, and what its server calls the file.
#[tokio::test(start_paused = true)]
async fn a_file_is_followed_to_where_it_is() {
    let internet = answering(|path| match path {
        "/first" => Reply::to("/files/last.txt"),
        _ => {
            let name = "content-disposition: attachment; filename=\"a.txt\"\r\n";
            Reply::chunked(name, "hello")
        }
    });
    let found = file(&internet, "http://example.org/first").await.unwrap();
    assert_eq!(found.address().path(), "/files/last.txt");
    assert_eq!(found.disposition(), Some("attachment; filename=\"a.txt\""));
    assert_eq!(found.length(), Length::Unsaid);
    assert_eq!(bytes(found).await, (b"hello".to_vec(), Ok(())));
}

/// A file with a part missing is no file.
#[tokio::test(start_paused = true)]
async fn an_answer_that_breaks_off_is_an_error_and_not_the_end() {
    let head = b"HTTP/1.1 200 OK\r\ncontent-length: 10\r\n\r\nhalf";
    let internet = answering(move |_| Reply::Bytes(head.to_vec()));
    let found = file(&internet, "http://example.org/").await.unwrap();
    assert_eq!(found.length(), Length::Said(10));
    let (came, end) = bytes(found).await;
    assert_eq!(
        (came.as_slice(), end),
        (&b"half"[..], Err(Failure::NotReached))
    );
}

/// The end of a connection is the end of a file only where a server that breaks off would look different.
#[tokio::test(start_paused = true)]
async fn half_of_a_file_is_never_taken_for_all_of_it() {
    const HEAD: &[u8] = b"HTTP/1.1 200 OK\r\n\r\n";
    const CHUNKED: &[u8] = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: Chunked\r\n\r\n5\r\nhello\r\n";
    let reply = |path: &str| match path {
        "/closed" => Reply::Bytes([HEAD, b"hello"].concat()),
        "/gone" => Reply::BreaksOff([HEAD, b"hello"].concat()),
        "/chunks" => Reply::Bytes([CHUNKED, b"0\r\n\r\n"].concat()),
        _ => Reply::Bytes(CHUNKED.to_vec()),
    };
    let internet = answering(reply);
    internet
        .tls_site(at(SITE, 443), "example.org", reply)
        .unwrap();
    let fetcher = fetcher(&internet, plain("")).trusting(internet.trust().unwrap());
    let whole = Some(Ok(()));
    let broken = Some(Err(Failure::NotReached));
    for (address, expected) in [
        // Nobody could tell these two apart.
        ("http://example.org/closed", None),
        ("http://example.org/gone", None),
        ("https://example.org/closed", whole),
        ("https://example.org/gone", broken),
        ("http://example.org/chunks", whole),
        ("http://example.org/half", broken),
        ("https://example.org/half", broken),
    ] {
        let found = match fetcher.file(link(address)).await {
            Ok(found) => {
                assert_eq!(found.length(), Length::Unsaid, "{address}");
                Some(bytes(found).await)
            }
            Err(failure) => {
                assert_eq!(failure, Failure::EndUnknown, "{address}");
                None
            }
        };
        let end = found.map(|(came, end)| {
            assert_eq!(came, b"hello", "{address}");
            end
        });
        assert_eq!(end, expected, "{address}");
    }
}

/// Only the answer has to begin in time.
#[tokio::test(start_paused = true)]
async fn a_slow_file_goes_on_and_a_silent_site_does_not() {
    let head = b"HTTP/1.1 200 OK\r\ncontent-length: 40\r\n\r\n".to_vec();
    let second = Duration::from_secs(1);
    let internet = answering(move |path| match path {
        "/slow" => Reply::Endless(head.clone(), b"x".to_vec(), second),
        _ => Reply::Silence,
    });
    let began = Instant::now();
    let found = file(&internet, "http://example.org/slow").await.unwrap();
    let (came, end) = bytes(found).await;
    assert_eq!((came.len(), end), (40, Ok(())));
    assert!(began.elapsed() >= 39 * second);
    let began = Instant::now();
    let silent = file(&internet, "http://example.org/silent").await;
    assert_eq!(silent.err(), Some(Failure::TooSlow));
    assert_eq!(began.elapsed(), 15 * second);
}

/// The same doors as for a page: a file is no way around them.
#[tokio::test(start_paused = true)]
async fn a_file_is_fetched_from_nowhere_that_a_page_is_not() {
    let internet = answering(|path| match path {
        "/inside" => Reply::to("http://10.0.0.1/secret"),
        "/gone" => Reply::Bytes(b"HTTP/1.1 410 Gone\r\n\r\n".to_vec()),
        _ => Reply::to("/again"),
    });
    internet.name("inside.example.org", &[&[ip("10.0.0.1")]]);
    for (address, expected) in [
        ("http://127.0.0.1/", Failure::NotAllowed),
        ("http://inside.example.org/", Failure::NotAllowed),
        ("http://example.org/inside", Failure::NotAllowed),
        ("http://example.org:6379/", Failure::Unsuitable),
        ("ftp://example.org/", Failure::Unsuitable),
        ("http://nobody.example.org/", Failure::NoSuchName),
        ("http://example.org/gone", Failure::Answered(410)),
        ("http://example.org/round", Failure::TooManyRedirects),
    ] {
        let found = file(&internet, address).await;
        assert_eq!(found.err(), Some(expected), "{address}");
    }
    let connected = internet.connected();
    assert!(connected.iter().all(|it| *it == at(SITE, 80)));
}
