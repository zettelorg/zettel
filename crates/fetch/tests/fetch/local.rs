//! What the admin of a server has opened.

use crate::support::*;

/// `address` with a page on `port`, and `name` leading there.
fn at_home(name: &str, address: &str, port: u16) -> Internet {
    let internet = Internet::new();
    internet.name(name, &[&[ip(address)]]);
    let reply = |_: &str| titled("At home");
    internet.site(at(address, port), reply);
    internet
}

fn only_https(allowed: &str) -> Rules {
    Rules::new(Schemes::OnlyHttps, allowed.parse().unwrap(), Vec::new())
}

#[tokio::test(start_paused = true)]
async fn what_is_listed_is_fetched_without_https_and_on_the_port_that_is_written() {
    for (allowed, name, address, port) in [
        ("192.168.0.0/16", "nas.lan", "192.168.1.5", 80),
        (
            "192.168.0.0/16:8080",
            "nas.example.org",
            "192.168.1.5",
            8080,
        ),
        ("[fd00::/8]:3000", "nas.lan", "fd00::5", 3000),
        ("home.example", "home.example", "10.0.0.5", 443),
        ("home.example:1024", "nas.home.example", "10.0.0.5", 1024),
        ("*.lan:65535", "nas.lan", "172.16.0.5", 65535),
        ("every-address:8096", "nas.lan", "192.168.1.5", 8096),
        // This machine, by an entry that is this address and nothing else.
        ("127.0.0.1:8096", "localhost", "127.0.0.1", 8096),
        ("192.168.0.0/16, 127.0.0.1", "nas.lan", "127.0.0.1", 80),
    ] {
        let internet = at_home(name, address, port);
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

#[tokio::test(start_paused = true)]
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
        // Nor this machine: a range that goes past it does not mean it.
        ("every-address", "nas.lan", "127.0.0.1"),
        ("126.0.0.0/7", "localhost", "127.0.0.1"),
        ("0.0.0.0/0, ::/0", "nas.lan", "::1"),
    ] {
        let internet = at_home(name, address, 80);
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
#[tokio::test(start_paused = true)]
async fn a_name_has_to_be_allowed_with_all_of_its_addresses() {
    for (answer, expected) in [
        (["192.168.1.5", "10.0.0.5"], Failure::NotAllowed),
        (["192.168.1.5", SITE], Failure::Unsuitable),
    ] {
        let internet = at_home("nas.lan", "192.168.1.5", 80);
        internet.name("nas.lan", &[&answer.map(ip)]);
        let found = page(&internet, only_https("192.168.0.0/16"), "http://nas.lan/").await;
        assert_eq!(found.err(), Some(expected));
        assert_eq!(internet.connected(), []);
    }
}

#[tokio::test(start_paused = true)]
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
        internet.site(at("192.168.1.5", 80), reply);
        let found = page(&internet, only_https("*.lan"), "http://nas.lan/").await;
        assert_eq!(found.err(), Some(Failure::NotAllowed), "{to}");
        assert_eq!(internet.connected(), [at("192.168.1.5", 80)], "{to}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_list_does_not_open_http_for_the_internet() {
    for allowed in ["every-address", "0.0.0.0/0", "example.org", "93.184.216.34"] {
        let internet = example();
        let found = page(&internet, only_https(allowed), "http://example.org/").await;
        assert_eq!(found.err(), Some(Failure::Unsuitable), "{allowed}");
        assert_eq!(internet.connected(), [], "{allowed}");
    }
}

/// A list opens machines, and of each the ports of the web. What else listens there is opened by its number.
#[tokio::test(start_paused = true)]
async fn ports_of_other_services_stay_closed() {
    for allowed in ["every-address", "192.168.1.5", "*.lan", "*.lan:8096"] {
        for port in [21, 22, 25, 53, 445, 1023, 2375, 5432, 6379, 8080, 9200] {
            let internet = at_home("nas.lan", "192.168.1.5", port);
            let link = format!("http://nas.lan:{port}/");
            let found = page(&internet, only_https(allowed), &link).await;
            assert_eq!(found.err(), Some(Failure::Unsuitable), "{allowed} {port}");
            assert_eq!(internet.connected(), []);
        }
    }
}

/// With IPv6 the server has a public address of its own, and its own port is there.
#[tokio::test(start_paused = true)]
async fn the_servers_own_address_is_opened_by_itself_alone() {
    let own = "2a02:810:1:2::3";
    for (allowed, opens) in [
        ("every-address", false),
        ("2a02:810:1::/48", false),
        ("zettel.example.org", false),
        ("2a02:810:1:2::3", true),
    ] {
        let internet = at_home("zettel.example.org", own, 80);
        internet.live_at(ip(own));
        let found = page(&internet, only_https(allowed), "http://zettel.example.org/").await;
        assert_eq!(found.is_ok(), opens, "{allowed}: {:?}", found.err());
        assert_eq!(internet.connected().len(), usize::from(opens), "{allowed}");
    }
}

/// An address of IPv4 that a link writes as one of IPv6 is fetched as the address of IPv4 that it is, or not at all.
#[tokio::test(start_paused = true)]
async fn an_address_written_as_another_kind_is_fetched_as_what_it_is() {
    for (allowed, link_to, expected) in [
        // The internet stays the internet: only `https`, whatever the list has.
        (
            "every-address",
            "http://[::ffff:93.184.216.34]/",
            Failure::Unsuitable,
        ),
        (
            "::/0",
            "http://[::ffff:93.184.216.34]/",
            Failure::Unsuitable,
        ),
        ("::/0", "http://[::ffff:5db8:d822]/", Failure::Unsuitable),
        // And what is inside stays shut where the list has only addresses of IPv6.
        ("::/0", "http://[::ffff:10.0.0.5]/", Failure::NotAllowed),
        ("::/0", "http://[64:ff9b::10.0.0.5]/", Failure::NotAllowed),
        ("fd00::/8", "http://[::ffff:10.0.0.5]/", Failure::NotAllowed),
    ] {
        let internet = Internet::new();
        for address in ["93.184.216.34", "10.0.0.5", "::ffff:10.0.0.5"] {
            internet.site(at(address, 80), |_: &str| titled("Reached"));
        }
        let found = page(&internet, only_https(allowed), link_to).await;
        assert_eq!(found.err(), Some(expected), "{allowed} {link_to}");
        assert_eq!(internet.connected(), [], "{allowed} {link_to}");
    }
    // What the list opens by its number is the same machine in that form, and is connected to by its number.
    let internet = at_home("nas.lan", "10.0.0.5", 80);
    let found = page(
        &internet,
        only_https("10.0.0.0/8"),
        "http://[::ffff:10.0.0.5]/",
    );
    assert_eq!(title(&found.await.unwrap()).as_deref(), Some("At home"));
    assert_eq!(internet.connected(), [at("10.0.0.5", 80)]);
}

/// A machine that cannot say which address it would connect from cannot say either that an address is not its own.
/// It fetches nothing until it can.
#[tokio::test(start_paused = true)]
async fn nothing_is_fetched_while_the_own_address_is_unknown() {
    for allowed in ["", "every-address", "93.184.216.34"] {
        let internet = example();
        internet.live_nowhere_known();
        let found = page(&internet, plain(allowed), "http://example.org/").await;
        assert_eq!(found.err(), Some(Failure::OwnAddressUnknown), "{allowed}");
        assert_eq!(internet.connected(), [], "{allowed}");
    }
}
