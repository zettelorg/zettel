//! What the tests here have in common.

pub(crate) use std::net::{IpAddr, SocketAddr};
pub(crate) use std::sync::Arc;

pub(crate) use url::Url;
pub(crate) use zettel_fetch::{Failure, Fetcher, Meter, Page, Rules, Schemes};
pub(crate) use zettel_fetch_mock::{Internet, Reply};

/// Of `example.org`, wherever a test needs one.
pub(crate) const SITE: &str = "93.184.216.34";
pub(crate) const OTHER: &str = "151.101.1.1";

pub(crate) fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

pub(crate) fn at(address: &str, port: u16) -> SocketAddr {
    SocketAddr::new(ip(address), port)
}

pub(crate) fn link(text: &str) -> Url {
    text.parse().unwrap()
}

/// `http` is fetched as well, so that most tests need no certificates.
pub(crate) fn plain(allowed: &str) -> Rules {
    Rules::new(Schemes::HttpToo, allowed.parse().unwrap(), Vec::new())
}

pub(crate) fn fetcher(internet: &Internet, rules: Rules) -> Fetcher {
    Fetcher::with_network(rules, Arc::new(internet.clone()))
}

pub(crate) async fn page(
    internet: &Internet,
    rules: Rules,
    address: &str,
) -> Result<Page, Failure> {
    let meter = Meter::default();
    fetcher(internet, rules).page(link(address), &meter).await
}

pub(crate) fn titled(title: &str) -> Reply {
    Reply::html(&format!("<html><head><title>{title}</title></head>"))
}

pub(crate) fn title(page: &Page) -> Option<String> {
    page.describe()?.title
}

/// `example.org` with a page on it.
pub(crate) fn example() -> Internet {
    let internet = Internet::new();
    internet.name("example.org", &[&[ip(SITE)]]);
    let reply = |_: &str| titled("An example");
    internet.site(at(SITE, 80), reply);
    internet
}

#[tokio::test(start_paused = true)]
async fn a_page_is_fetched() {
    let internet = example();
    let found = page(&internet, plain(""), "http://example.org/a").await;
    assert_eq!(title(&found.unwrap()).as_deref(), Some("An example"));
    assert_eq!(internet.looked_up(), ["example.org."]);
    assert_eq!(internet.connected(), [at(SITE, 80)]);
}
