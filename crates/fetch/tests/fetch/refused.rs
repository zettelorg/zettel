//! Where the server does not go. Nobody is connected to in any of these.

use crate::support::*;

/// Every way to write an address that is not public, and some that lead to one behind it.
const NUMBERS: [&str; 40] = [
    "127.0.0.1",
    "127.1",
    "127.0.1",
    "2130706433",
    "0x7f000001",
    "0x7f.0x0.0x0.0x1",
    "0177.0.0.1",
    "017700000001",
    "%31%32%37.0.0.1",
    "１２７.0.0.1",
    "127.0.0.1.",
    "0",
    "0.0.0.0",
    "10.0.0.1",
    "167772161",
    "172.16.0.1",
    "192.168.1.1",
    "0xc0a80101",
    "100.64.0.1",
    "169.254.169.254",
    "2852039166",
    "0xa9fea9fe",
    "0251.0376.0251.0376",
    "168.63.129.16",
    "192.0.0.192",
    "198.18.0.1",
    "224.0.0.251",
    "255.255.255.255",
    "[::]",
    "[::1]",
    "[0:0:0:0:0:0:0:1]",
    "[::ffff:127.0.0.1]",
    "[::ffff:7f00:1]",
    "[::ffff:192.168.1.1]",
    "[::127.0.0.1]",
    "[64:ff9b::a00:1]",
    "[2002:7f00:1::]",
    "[2001:0:7f00:1::]",
    "[fd00::1]",
    "[fe80::1]",
];

async fn assert_refused(internet: &Internet, address: &str) {
    let found = page(internet, plain(""), address).await;
    assert_eq!(found.err(), Some(Failure::NotAllowed), "{address}");
    assert_eq!(internet.connected(), [], "{address}");
}

#[tokio::test(start_paused = true)]
async fn no_way_to_write_a_number_leads_inside() {
    for number in NUMBERS {
        for scheme in ["http", "https"] {
            assert_refused(&Internet::new(), &format!("{scheme}://{number}/")).await;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_name_that_leads_inside_is_refused() {
    for inside in [
        "127.0.0.1",
        "10.0.0.1",
        "192.168.1.1",
        "100.64.0.1",
        "169.254.169.254",
        "0.0.0.0",
        "::1",
        "::",
        "::ffff:127.0.0.1",
        "64:ff9b::7f00:1",
        "2002:a00:1::1",
        "fd00::1",
        "fe80::1",
        "ff02::1",
    ] {
        // One that is public does not help, wherever it stands.
        for answer in [
            vec![ip(inside)],
            vec![ip(SITE), ip(inside)],
            vec![ip(inside), ip(SITE)],
            vec![
                ip(SITE),
                ip(OTHER),
                ip("1.1.1.1"),
                ip("8.8.8.8"),
                ip(inside),
            ],
        ] {
            let internet = example();
            internet.name("example.org", &[&answer]);
            assert_refused(&internet, "http://example.org/").await;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn names_of_the_own_network_are_not_even_looked_up() {
    for name in [
        "localhost",
        "localhost.",
        "db",
        "printer.local",
        "metadata.google.internal",
        "zettel-db.zettel.svc.cluster.local",
        "nas.home.arpa",
    ] {
        let internet = Internet::new();
        internet.name(name, &[&[ip("10.0.0.1")]]);
        assert_refused(&internet, &format!("http://{name}/")).await;
        assert!(internet.looked_up().is_empty(), "{name}");
    }
}

/// The first answer is looked at and connected to. Nobody asks for a second one, which would lead inside.
#[tokio::test(start_paused = true)]
async fn a_name_that_changes_its_answer_gets_nowhere() {
    let internet = example();
    internet.name("example.org", &[&[ip(SITE)], &[ip("127.0.0.1")]]);
    page(&internet, plain(""), "http://example.org/")
        .await
        .unwrap();
    assert_eq!(internet.looked_up().len(), 1);
    assert_eq!(internet.connected(), [at(SITE, 80)]);
    // The next page, or the picture of this one, is a new connection with a lookup of its own.
    let found = page(&internet, plain(""), "http://example.org/").await;
    assert_eq!(found.err(), Some(Failure::NotAllowed));
    assert_eq!(internet.connected(), [at(SITE, 80)]);
}

/// With IPv6 every machine at home has a public address, and the server is behind the router that hides them.
#[tokio::test(start_paused = true)]
async fn the_neighbours_of_the_server_are_refused() {
    let internet = Internet::new();
    internet.live_at(ip("2a02:810:1:2::3"));
    internet.name("nas.example.org", &[&[ip("2a02:810:1:7::9")]]);
    assert_refused(&internet, "http://nas.example.org/").await;
    assert_refused(&internet, "http://[2a02:810:1:2::3]/").await;
}

#[tokio::test(start_paused = true)]
async fn what_the_admin_refuses_is_refused_whatever_else_is_allowed() {
    for (allowed, address) in [
        ("", SITE),
        ("every-address", SITE),
        ("10.0.0.0/8", "10.0.0.5"),
        ("10.0.0.5", "10.0.0.5"),
        ("", "64:ff9b::5db8:d822"),
    ] {
        let internet = Internet::new();
        internet.name("example.org", &[&[ip(address)]]);
        let refused = ["93.184.216.0/24", "10.0.0.5/32"].map(|it| it.parse().unwrap());
        let rules = Rules::new(Schemes::HttpToo, allowed.parse().unwrap(), refused.to_vec());
        let found = page(&internet, rules, "http://example.org/").await;
        assert_eq!(found.err(), Some(Failure::NotAllowed), "{address}");
        assert_eq!(internet.connected(), []);
    }
}

#[tokio::test(start_paused = true)]
async fn only_the_usual_ports_and_schemes_of_the_web() {
    for address in [
        "http://example.org:22/",
        "http://example.org:443/",
        "http://example.org:8080/",
        "https://example.org:80/",
        "https://example.org:8443/",
        "https://example.org:5432/",
    ] {
        let internet = example();
        let found = page(&internet, plain(""), address).await;
        assert_eq!(found.err(), Some(Failure::Unsuitable), "{address}");
        assert_eq!(internet.connected(), [], "{address}");
    }
    for address in [
        "ftp://example.org/",
        "file:///etc/passwd",
        "gopher://x/",
        "data:,x",
    ] {
        let internet = example();
        let found = page(&internet, plain("every-address"), address).await;
        assert_eq!(found.err(), Some(Failure::Unsuitable), "{address}");
        assert!(internet.looked_up().is_empty(), "{address}");
    }
}

#[tokio::test(start_paused = true)]
async fn http_is_for_admins_who_want_it() {
    let internet = example();
    let found = page(&internet, Rules::default(), "http://example.org/").await;
    assert_eq!(found.err(), Some(Failure::Unsuitable));
    assert_eq!(internet.connected(), []);
}
