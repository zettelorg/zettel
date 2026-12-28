//! Being sent on. Each address is looked at like the first one.

use crate::support::*;

/// `example.org` sends everybody on to `to`.
async fn sending_to(to: &'static str) -> Internet {
    let internet = Internet::new();
    internet.name("example.org", &[&[ip(SITE)]]);
    internet
        .site(at(SITE, 80), move |_| Reply::to(to))
        .await
        .unwrap();
    internet
}

#[tokio::test]
async fn a_redirect_leads_no_further_inside_than_a_link() {
    for (to, expected) in [
        ("http://127.0.0.1/", Failure::NotAllowed),
        ("http://2130706433/", Failure::NotAllowed),
        ("http://[::ffff:10.0.0.1]/", Failure::NotAllowed),
        (
            "http://169.254.169.254/latest/meta-data/",
            Failure::NotAllowed,
        ),
        ("//192.168.1.1/", Failure::NotAllowed),
        ("http://inside.example.org/", Failure::NotAllowed),
        ("http://localhost/", Failure::NotAllowed),
        ("http://example.org:6379/", Failure::Unsuitable),
        ("file:///etc/passwd", Failure::Unsuitable),
        ("gopher://127.0.0.1:6379/_x", Failure::Unsuitable),
        ("http://[", Failure::Unsuitable),
    ] {
        let internet = sending_to(to).await;
        internet.name("inside.example.org", &[&[ip("10.0.0.1")]]);
        let found = page(&internet, plain(""), "http://example.org/").await;
        assert_eq!(found.err(), Some(expected), "{to}");
        assert_eq!(internet.connected(), [at(SITE, 80)], "{to}");
    }
}

/// The name was public a moment ago, when it was the first address.
#[tokio::test]
async fn a_redirect_to_the_same_name_is_looked_at_again() {
    let internet = sending_to("/again").await;
    internet.name("example.org", &[&[ip(SITE)], &[ip("127.0.0.1")]]);
    let found = page(&internet, plain(""), "http://example.org/").await;
    assert_eq!(found.err(), Some(Failure::NotAllowed));
    assert_eq!(internet.connected(), [at(SITE, 80)]);
}

#[tokio::test]
async fn a_picture_is_fetched_by_the_same_rules() {
    let internet = sending_to("http://192.168.1.1/a.png").await;
    let fetcher = fetcher(&internet, plain(""));
    for picture in ["http://example.org/a.png", "http://10.0.0.1/a.png"] {
        let found = fetcher
            .picture(picture.parse().unwrap(), &Meter::default())
            .await;
        assert_eq!(found.err(), Some(Failure::NotAllowed), "{picture}");
    }
    assert_eq!(internet.connected(), [at(SITE, 80)]);
}

#[tokio::test]
async fn it_goes_five_times_and_not_for_ever() {
    let internet = Internet::new();
    internet.name("example.org", &[&[ip(SITE)]]);
    let reply = |path: &str| match path.trim_start_matches('/').parse::<u32>() {
        Ok(0) => titled("The end"),
        Ok(left) => Reply::to(&format!("/{}", left - 1)),
        Err(_) => Reply::to("/around"),
    };
    internet.site(at(SITE, 80), reply).await.unwrap();
    let found = page(&internet, plain(""), "http://example.org/5")
        .await
        .unwrap();
    assert_eq!(title(&found).as_deref(), Some("The end"));
    for path in ["6", "around"] {
        let before = internet.requests().len();
        let found = page(&internet, plain(""), &format!("http://example.org/{path}")).await;
        assert_eq!(found.err(), Some(Failure::TooManyRedirects), "{path}");
        assert_eq!(internet.requests().len() - before, 6, "{path}");
    }
}

/// From there on somebody on the way could say what is on the page.
#[tokio::test]
async fn https_does_not_lead_to_http() {
    let internet = example().await;
    let to = |_: &str| Reply::to("http://example.org/");
    internet
        .tls_site(at(SITE, 443), "example.org", to)
        .await
        .unwrap();
    let fetcher = fetcher(&internet, plain("")).trusting(internet.trust().unwrap());
    let found = fetcher
        .page("https://example.org/", &Meter::default())
        .await;
    assert_eq!(found.err(), Some(Failure::Unsuitable));
    assert_eq!(internet.connected(), [at(SITE, 443)]);
}
