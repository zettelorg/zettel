//! What another site gets to know, and what the log does.

use std::io::Write;
use std::sync::Mutex;

use tracing_subscriber::filter::LevelFilter;

use crate::support::*;

#[tokio::test(start_paused = true)]
async fn a_request_says_nothing_of_whom_it_is_for() {
    let internet = example();
    let link = "http://ana:hunter2@example.org/a%20b/?q=1&r=%2F#a-secret";
    page(&internet, plain(""), link).await.unwrap();
    let request = internet.requests().remove(0);
    let mut lines: Vec<&str> = request.trim_end().lines().collect();
    assert_eq!(lines.remove(0), "GET /a%20b/?q=1&r=%2F HTTP/1.1");
    lines.sort_unstable();
    assert_eq!(
        lines,
        [
            "accept-encoding: identity",
            "accept: text/html,application/xhtml+xml",
            "connection: close",
            "host: example.org",
            "user-agent: Zettel link preview",
        ]
    );
}

/// What one site has set goes to nobody, not even back to it.
#[tokio::test(start_paused = true)]
async fn no_cookie_is_kept_and_no_site_learns_where_a_link_was() {
    let internet = Internet::new();
    internet.name("example.org", &[&[ip(SITE)]]);
    let reply = |path: &str| match path {
        "/" => Reply::Bytes(
            b"HTTP/1.1 302 Found\r\nset-cookie: a=b\r\nlocation: /next\r\n\r\n".to_vec(),
        ),
        _ => titled("Next"),
    };
    internet.site(at(SITE, 80), reply);
    page(&internet, plain(""), "http://example.org/")
        .await
        .unwrap();
    let requests = internet.requests();
    assert_eq!(requests.len(), 2);
    for request in requests {
        let request = request.to_lowercase();
        assert!(
            !request.contains("cookie") && !request.contains("referer"),
            "{request}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_certificate_has_to_be_for_the_name() {
    let internet = Internet::new();
    for name in ["example.org", "other.example.org"] {
        internet.name(name, &[&[ip(SITE)]]);
    }
    let reply = |_: &str| titled("Safe");
    internet
        .tls_site(at(SITE, 443), "example.org", reply)
        .unwrap();
    let trusting = fetcher(&internet, Rules::default()).trusting(internet.trust().unwrap());
    let meter = Meter::default();
    let found = trusting
        .page(link("https://example.org/"), &meter)
        .await
        .unwrap();
    assert_eq!(title(&found).as_deref(), Some("Safe"));
    // With a dot at the end it is the same name.
    trusting
        .page(link("https://example.org./"), &meter)
        .await
        .unwrap();
    let before = internet.requests().len();
    let found = trusting
        .page(link("https://other.example.org/"), &meter)
        .await;
    assert_eq!(found.err(), Some(Failure::NotReached));
    // The system knows nothing of a certificate that a test has made.
    let found = page(&internet, Rules::default(), "https://example.org/").await;
    assert_eq!(found.err(), Some(Failure::NotReached));
    assert_eq!(internet.requests().len(), before, "nothing was said");
}

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Whoever reads the log of a server is not to read what its people link to.
#[tokio::test(start_paused = true)]
async fn no_address_is_in_the_log_whatever_it_is_set_to() {
    let log = Log::default();
    let writer = log.clone();
    // It also takes what libraries write by the older crate `log`.
    tracing_subscriber::fmt()
        .with_max_level(LevelFilter::TRACE)
        .with_writer(move || writer.clone())
        .init();
    let internet = example();
    let to = |_: &str| Reply::to("https://example.org/secret-page");
    internet.site(at(OTHER, 80), to);
    internet.name("other.example.org", &[&[ip(OTHER)]]);
    let reply = |_: &str| titled("x");
    internet
        .tls_site(at(SITE, 443), "example.org", reply)
        .unwrap();
    let trusting = fetcher(&internet, plain("")).trusting(internet.trust().unwrap());
    let meter = Meter::default();
    let found = trusting
        .page(link("http://other.example.org/secret-link"), &meter)
        .await;
    found.unwrap();
    for address in [
        "https://nobody.example.org/secret",
        "http://10.0.0.1/secret",
    ] {
        trusting.page(link(address), &meter).await.unwrap_err();
    }
    let system = fetcher(&internet, plain(""));
    system
        .page(link("https://example.org/secret"), &meter)
        .await
        .unwrap_err();
    tracing::info!("the log works");
    let text = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert!(text.contains("the log works"));
    // The mock's own side of TLS writes as well: it is another program in truth, and knows the name.
    let ours: Vec<&str> = text
        .lines()
        .filter(|line| !line.contains("rustls::server"))
        .collect();
    for secret in ["secret", "example.org", SITE, OTHER, "10.0.0.1"] {
        let found = ours.iter().find(|line| line.contains(secret));
        assert_eq!(found, None, "{secret}");
    }
}
