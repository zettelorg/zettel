//! What the admin of a server has opened.

use crate::support::*;

/// `address` with a page on `port`, and `name` leading there.
async fn at_home(name: &str, address: &str, port: u16) -> Internet {
    let internet = Internet::new();
    internet.name(name, &[&[ip(address)]]);
    let reply = |_: &str| titled("At home");
    internet.site(at(address, port), reply).await.unwrap();
    internet
}

fn only_https(allowed: &str) -> Rules {
    Rules {
        schemes: Schemes::OnlyHttps,
        ..plain(allowed)
    }
}

#[tokio::test]
async fn what_is_listed_is_fetched_without_https_and_on_other_ports() {
    for (allowed, name, address, port) in [
        ("192.168.0.0/16", "nas.lan", "192.168.1.5", 80),
        ("192.168.0.0/16", "nas.example.org", "192.168.1.5", 8080),
        ("fd00::/8", "nas.lan", "fd00::5", 3000),
        ("home.example", "home.example", "10.0.0.5", 443),
        ("home.example", "nas.home.example", "10.0.0.5", 1024),
        ("*.lan", "nas.lan", "172.16.0.5", 65535),
        ("nas", "nas", "10.0.0.5", 80),
        ("every-address", "nas.lan", "127.0.0.1", 8096),
        ("127.0.0.0/8", "localhost", "127.0.0.1", 8096),
    ] {
        let internet = at_home(name, address, port).await;
        let link = format!("http://{name}:{port}/");
        let found = page(&internet, only_https(allowed), &link).await;
        let found = found.unwrap_or_else(|error| panic!("{allowed} {link}: {error}"));
        assert_eq!(
            title(&found).as_deref(),
            Some("At home"),
            "{allowed} {link}"
        );
        assert_eq!(internet.connected(), [at(address, port)]);
        let request = internet.requests().remove(0);
        let host = if port == 80 {
            name.to_owned()
        } else {
            format!("{name}:{port}")
        };
        assert!(request.contains(&format!("host: {host}\r\n")), "{request}");
    }
}

#[tokio::test]
async fn what_is_beside_the_list_is_refused() {
    for (allowed, name, address) in [
        ("192.168.0.0/16", "nas.lan", "192.169.0.0"),
        ("192.168.0.0/24", "nas.lan", "192.168.1.0"),
        ("192.168.0.0/16", "nas.lan", "10.0.0.5"),
        // The list says whose names these are, and not where they may lead.
        ("*.lan", "nas.lan", "127.0.0.1"),
        ("*.lan", "nas.lan", "169.254.169.254"),
        ("*.lan", "nas.example.org", "192.168.1.5"),
        ("home.example", "nothome.example.org", "192.168.1.5"),
        ("every-address", "nas.lan", "169.254.169.254"),
        ("every-address", "nas.lan", "::ffff:169.254.169.254"),
        ("every-address", "nas.lan", "fd00:ec2::254"),
        ("0.0.0.0/0", "nas.lan", "169.254.170.2"),
    ] {
        let internet = at_home(name, address, 80).await;
        let found = page(&internet, only_https(allowed), &format!("http://{name}/")).await;
        // 192.169.0.0 is public, and `http` is not for there.
        let expected = if address == "192.169.0.0" {
            Failure::Unsuitable
        } else {
            Failure::NotAllowed
        };
        assert_eq!(found.err(), Some(expected), "{allowed} {name} {address}");
        assert_eq!(internet.connected(), [], "{allowed} {name} {address}");
    }
}

/// One address that is not open keeps the whole name out, and one that is public keeps to the rules for those.
#[tokio::test]
async fn a_name_has_to_be_allowed_with_all_of_its_addresses() {
    for (answer, expected) in [
        (["192.168.1.5", "10.0.0.5"], Failure::NotAllowed),
        (["192.168.1.5", SITE], Failure::Unsuitable),
    ] {
        let internet = at_home("nas.lan", "192.168.1.5", 80).await;
        internet.name("nas.lan", &[&answer.map(ip)]);
        let found = page(&internet, only_https("192.168.0.0/16"), "http://nas.lan/").await;
        assert_eq!(found.err(), Some(expected));
        assert_eq!(internet.connected(), []);
    }
}

#[tokio::test]
async fn an_allowed_address_cannot_send_the_server_to_another() {
    for to in [
        "http://10.0.0.1/",
        "http://127.0.0.1/",
        "http://169.254.169.254/latest/meta-data/iam/",
        "http://[::ffff:169.254.169.254]/",
    ] {
        let internet = Internet::new();
        internet.name("nas.lan", &[&[ip("192.168.1.5")]]);
        let reply = move |_: &str| Reply::to(to);
        internet.site(at("192.168.1.5", 80), reply).await.unwrap();
        let found = page(&internet, only_https("*.lan"), "http://nas.lan/").await;
        assert_eq!(found.err(), Some(Failure::NotAllowed), "{to}");
        assert_eq!(internet.connected(), [at("192.168.1.5", 80)], "{to}");
    }
}

#[tokio::test]
async fn the_list_does_not_open_http_for_the_internet() {
    for allowed in ["every-address", "0.0.0.0/0", "example.org", "93.184.216.34"] {
        let internet = example().await;
        let found = page(&internet, only_https(allowed), "http://example.org/").await;
        assert_eq!(found.err(), Some(Failure::Unsuitable), "{allowed}");
        assert_eq!(internet.connected(), [], "{allowed}");
    }
}

#[tokio::test]
async fn ports_of_other_services_stay_closed() {
    for port in [21, 22, 25, 53, 110, 445, 1023] {
        let internet = at_home("nas.lan", "192.168.1.5", port).await;
        let link = format!("http://nas.lan:{port}/");
        let found = page(&internet, only_https("every-address"), &link).await;
        assert_eq!(found.err(), Some(Failure::Unsuitable), "{port}");
        assert_eq!(internet.connected(), []);
    }
}
