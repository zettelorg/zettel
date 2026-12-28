use super::*;

const SITE: &str = "93.184.216.34";

fn rules(schemes: Schemes, allowed: &str, refused: &[&str]) -> Rules {
    let refused = refused.iter().map(|it| it.parse().unwrap());
    Rules::new(schemes, allowed.parse().unwrap(), refused.collect())
}

fn target(address: &str) -> Target {
    Target::read(&address.parse().unwrap()).unwrap()
}

/// What the door says to `address`, whose name leads to `found`.
fn admit(rules: &Rules, address: &str, found: &[&str]) -> Result<Vec<SocketAddr>, Refusal> {
    admit_after(rules, Trail::Plain, address, found)
}

fn admit_after(
    rules: &Rules,
    trail: Trail,
    address: &str,
    found: &[&str],
) -> Result<Vec<SocketAddr>, Refusal> {
    let found: Vec<IpAddr> = found.iter().map(|ip| ip.parse().unwrap()).collect();
    let open = rules.admit(&target(address), trail, &found, &|_| Own::NoWay)?;
    Ok(open.into_iter().map(Reachable::address).collect())
}

#[test]
fn only_http_and_https_are_addresses_to_go_to() {
    for address in ["ftp://example.org/", "file:///etc/passwd", "data:,x"] {
        let read = Target::read(&address.parse().unwrap());
        assert_eq!(read.err(), Some(Refusal::Unsuitable), "{address}");
    }
    let read = target("HTTPS://Example.ORG:8443/a?b#c");
    assert_eq!(read.scheme(), Scheme::Https);
    assert_eq!(read.host(), &Host::Domain("example.org".to_owned()));
}

/// What comes out is what was looked at, with the port of the address, and nothing else.
#[test]
fn the_addresses_that_were_looked_at_are_the_ones_to_connect_to() {
    let only_public = Rules::default();
    let open = admit(&only_public, "https://example.org/", &[SITE, "1.1.1.1"]);
    let expected = [SITE, "1.1.1.1"].map(|ip| SocketAddr::new(ip.parse().unwrap(), 443));
    assert_eq!(open, Ok(expected.to_vec()));
    // A name that leads nowhere opens nothing.
    assert_eq!(admit(&only_public, "https://example.org/", &[]), Ok(vec![]));
}

/// Whoever answers for a name decides which of its addresses is taken.
#[test]
fn one_address_that_is_not_allowed_spoils_all() {
    let only_public = Rules::default();
    for found in [
        ["10.0.0.1", SITE],
        [SITE, "10.0.0.1"],
        [SITE, "::ffff:127.0.0.1"],
        [SITE, "169.254.169.254"],
    ] {
        let open = admit(&only_public, "https://example.org/", &found);
        assert_eq!(open, Err(Refusal::NotAllowed), "{found:?}");
    }
    // One public address among opened ones keeps the name to the rules for the internet.
    let opened = rules(Schemes::OnlyHttps, "192.168.0.0/16", &[]);
    let found = ["192.168.1.5", SITE];
    let open = admit(&opened, "http://nas.example.org:8080/", &found);
    assert_eq!(open, Err(Refusal::Unsuitable));
    assert!(admit(&opened, "https://nas.example.org/", &found).is_ok());
}

#[test]
fn the_scheme_and_the_port_fit_whose_the_address_is() {
    let list = "192.168.0.0/16, 192.168.1.5:8096";
    let https = rules(Schemes::OnlyHttps, list, &[]);
    let http_too = rules(Schemes::HttpToo, list, &[]);
    for (address, found, only_https, with_http) in [
        ("https://example.org/", SITE, true, true),
        ("https://example.org:8443/", SITE, false, false),
        ("https://example.org:80/", SITE, false, false),
        ("http://example.org/", SITE, false, true),
        ("http://example.org:8080/", SITE, false, false),
        ("http://example.org:443/", SITE, false, false),
        // What the list opens: without https, and on the port that it names.
        ("http://nas.lan/", "192.168.1.5", true, true),
        ("https://nas.lan/", "192.168.1.5", true, true),
        ("http://nas.lan:443/", "192.168.1.5", true, true),
        ("http://nas.lan:8096/", "192.168.1.5", true, true),
        ("https://nas.lan:8096/", "192.168.1.5", true, true),
        ("http://nas.lan:8096/", "192.168.1.6", false, false),
        ("https://nas.lan:8443/", "192.168.1.5", false, false),
        ("http://nas.lan:25/", "192.168.1.5", false, false),
        ("http://nas.lan:5432/", "192.168.1.5", false, false),
    ] {
        for (rules, expected) in [(&https, only_https), (&http_too, with_http)] {
            let open = admit(rules, address, &[found]);
            let expected = if expected {
                None
            } else {
                Some(Refusal::Unsuitable)
            };
            assert_eq!(open.err(), expected, "{address} {:?}", rules.schemes());
        }
    }
}

/// From there on somebody on the way could say what is on the page.
#[test]
fn https_does_not_lead_to_http_in_public() {
    let http_too = rules(Schemes::HttpToo, "192.168.0.0/16", &[]);
    let first = target("https://example.org/");
    let trail = Trail::default().after(&first);
    assert_eq!(trail, Trail::Encrypted);
    assert_eq!(trail.after(&target("http://example.org/")), trail);
    assert_eq!(
        Trail::Plain.after(&target("http://example.org/")),
        Trail::Plain
    );
    let public = admit_after(&http_too, trail, "http://example.org/", &[SITE]);
    assert_eq!(public, Err(Refusal::Unsuitable));
    assert!(admit_after(&http_too, trail, "http://nas.lan/", &["192.168.1.5"]).is_ok());
}

#[test]
fn what_the_admin_refuses_is_refused_whatever_else_is_allowed() {
    for allowed in ["", "every-address", "10.0.0.0/8", "10.0.0.5"] {
        let closed = rules(
            Schemes::HttpToo,
            allowed,
            &["93.184.216.0/24", "10.0.0.5/32"],
        );
        for found in [SITE, "10.0.0.5", "::ffff:10.0.0.5", "64:ff9b::5db8:d822"] {
            let open = admit(&closed, "http://example.org/", &[found]);
            assert_eq!(open, Err(Refusal::NotAllowed), "{allowed:?} {found}");
        }
    }
}

/// The address that this machine would connect from says which public addresses are its own network.
#[test]
fn the_neighbours_of_the_server_are_not_public_to_it() {
    let only_public = Rules::default();
    let own = |to: SocketAddr| {
        let own: IpAddr = "2a02:810:1:2::3".parse().unwrap();
        if to.is_ipv6() {
            Own::Address(own)
        } else {
            Own::NoWay
        }
    };
    let from_there = |ip: &str| {
        let found: [IpAddr; 1] = [ip.parse().unwrap()];
        only_public.admit(&target("https://example.org/"), Trail::Plain, &found, &own)
    };
    let neighbour = from_there("2a02:810:1:7::9");
    assert_eq!(neighbour.err(), Some(Refusal::NotAllowed));
    assert!(from_there("2a02:810:2:7::9").is_ok());
    assert!(from_there(SITE).is_ok());
}

/// A machine that cannot say which address it would connect from does not know either whether an address is its
/// own. Nothing is opened then, whatever the list says, and nobody is blamed for it.
#[test]
fn nothing_is_admitted_while_the_own_address_is_unknown() {
    for allowed in ["", "every-address", "192.168.0.0/16", "192.168.1.5"] {
        let rules = rules(Schemes::HttpToo, allowed, &[]);
        for (address, found) in [
            ("https://example.org/", [SITE, "1.1.1.1"]),
            ("http://nas.example.org/", ["192.168.1.5", "192.168.1.6"]),
        ] {
            let found = found.map(|ip| ip.parse::<IpAddr>().unwrap());
            for unknown_at in 0..found.len() {
                let own = |to: SocketAddr| {
                    if to.ip() == found[unknown_at] {
                        Own::Unknown
                    } else {
                        Own::NoWay
                    }
                };
                let open = rules.admit(&target(address), Trail::Plain, &found, &own);
                assert_eq!(open.err(), Some(Refusal::Unknown), "{allowed:?} {address}");
            }
        }
    }
}

/// **An address of IPv4 that is written as one of IPv6 is judged as the one of IPv4 that it is, and is what comes
/// out.** One of IPv6 that holds one of IPv4 in a way that a network takes apart is at most what that one is. So no
/// entry opens through such a form what the rules of IPv4 keep shut, and nothing of the internet is fetched through
/// it in a way that it is not by its number.
#[test]
fn an_address_inside_of_another_is_judged_as_what_it_holds() {
    let v4 = |ip: &str, port| Ok(vec![SocketAddr::new(ip.parse().unwrap(), port)]);
    for (allowed, address, found, expected) in [
        // The internet, through the list: as by its number, so only `https` on its port.
        (
            "every-address",
            "http://x.example.org/",
            "::ffff:93.184.216.34",
            Err(Refusal::Unsuitable),
        ),
        (
            "::/0",
            "http://x.example.org/",
            "::ffff:93.184.216.34",
            Err(Refusal::Unsuitable),
        ),
        (
            "every-address",
            "http://x.example.org/",
            "93.184.216.34",
            Err(Refusal::Unsuitable),
        ),
        (
            "every-address",
            "https://x.example.org/",
            "::ffff:93.184.216.34",
            v4(SITE, 443),
        ),
        (
            "",
            "https://x.example.org/",
            "::ffff:93.184.216.34",
            v4(SITE, 443),
        ),
        (
            "every-address",
            "http://x.example.org/",
            "64:ff9b::5db8:d822",
            Err(Refusal::Unsuitable),
        ),
        (
            "every-address",
            "http://x.example.org/",
            "2002:5db8:d822::1",
            Err(Refusal::Unsuitable),
        ),
        // Inner addresses of IPv4, through a range of IPv6.
        (
            "::/0",
            "http://x.example.org/",
            "::ffff:10.0.0.5",
            Err(Refusal::NotAllowed),
        ),
        (
            "::/0",
            "http://x.example.org/",
            "64:ff9b::10.0.0.5",
            Err(Refusal::NotAllowed),
        ),
        (
            "::/0",
            "http://x.example.org/",
            "::10.0.0.5",
            Err(Refusal::NotAllowed),
        ),
        (
            "::/0",
            "http://x.example.org/",
            "2002:a00:5::1",
            Err(Refusal::NotAllowed),
        ),
        (
            "::/0",
            "http://x.example.org/",
            "10.0.0.5",
            Err(Refusal::NotAllowed),
        ),
        // What the rules of IPv4 open is open in that form too, and is connected to by its number.
        (
            "10.0.0.0/8",
            "http://x.example.org/",
            "::ffff:10.0.0.5",
            v4("10.0.0.5", 80),
        ),
        (
            "10.0.0.0/8:8096",
            "http://x.example.org:8096/",
            "::ffff:10.0.0.5",
            v4("10.0.0.5", 8096),
        ),
        (
            "10.0.0.0/8",
            "http://x.example.org:8096/",
            "::ffff:10.0.0.5",
            Err(Refusal::Unsuitable),
        ),
        (
            "::ffff:10.0.0.5",
            "http://x.example.org/",
            "10.0.0.5",
            v4("10.0.0.5", 80),
        ),
        // This machine and the credentials, by their own entry alone, in that form as in the other.
        (
            "every-address, ::/0",
            "http://x.example.org/",
            "::ffff:127.0.0.1",
            Err(Refusal::NotAllowed),
        ),
        (
            "every-address, ::/0",
            "http://x.example.org/",
            "::ffff:169.254.169.254",
            Err(Refusal::NotAllowed),
        ),
        (
            "127.0.0.1",
            "http://x.example.org/",
            "::ffff:127.0.0.1",
            v4("127.0.0.1", 80),
        ),
    ] {
        let rules = rules(Schemes::OnlyHttps, allowed, &[]);
        let open = admit(&rules, address, &[found]);
        assert_eq!(open, expected, "{allowed:?} {address} {found}");
    }
}

#[test]
fn a_number_is_known_and_a_name_is_asked_about_if_it_can_lead_anywhere() {
    let only_public = Rules::default();
    let find = |rules: &Rules, address: &str| rules.find(&target(address));
    let known = |ip: &str| Ok(Whereabouts::Known(ip.parse().unwrap()));
    assert_eq!(find(&only_public, "http://2130706433/"), known("127.0.0.1"));
    assert_eq!(find(&only_public, "http://[::1]/"), known("::1"));
    let ask = |name: &str| Ok(Whereabouts::Ask(name.to_owned()));
    assert_eq!(
        find(&only_public, "https://example.org/"),
        ask("example.org.")
    );
    for name in ["db", "localhost", "nas.lan", "zettel.svc.cluster.local"] {
        let found = find(&only_public, &format!("http://{name}/"));
        assert_eq!(found, Err(Refusal::NotAllowed), "{name}");
    }
    let opened = rules(Schemes::OnlyHttps, "*.lan", &[]);
    assert_eq!(find(&opened, "http://nas.lan/"), ask("nas.lan."));
}
