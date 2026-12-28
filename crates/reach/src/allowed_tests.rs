use super::*;

fn list(text: &str) -> Allowed {
    text.parse().unwrap()
}

fn judge(allowed: &Allowed, ip: &str, name: Option<&str>) -> Verdict {
    allowed.judge(ip.parse().unwrap(), name, None)
}

const CREDENTIALS: [&str; 9] = [
    "169.254.169.254",
    "169.254.170.2",
    "100.100.100.200",
    "168.63.129.16",
    "192.0.0.192",
    "fd00:ec2::254",
    "::ffff:169.254.169.254",
    "64:ff9b::169.254.169.254",
    "fe80::1",
];

#[test]
fn without_a_list_only_what_is_public_is_allowed() {
    let nothing = list(" , ");
    assert!(nothing.is_empty());
    assert_eq!(judge(&nothing, "93.184.216.34", None), Verdict::Public);
    for ip in ["127.0.0.1", "10.0.0.1", "::1", "fd00::1", "::ffff:10.0.0.1"] {
        assert_eq!(
            judge(&nothing, ip, Some("example.org")),
            Verdict::Refused,
            "{ip}"
        );
    }
}

#[test]
fn a_range_opens_what_is_in_it_and_nothing_beside_it() {
    let allowed = list("192.168.0.0/16, fd00::/8 , 10.0.0.5");
    for (ip, expected) in [
        ("192.168.0.0", Verdict::Opened),
        ("192.168.255.255", Verdict::Opened),
        ("192.167.255.255", Verdict::Public),
        ("192.169.0.0", Verdict::Public),
        ("fdff::1", Verdict::Opened),
        ("fcff::1", Verdict::Refused),
        ("10.0.0.5", Verdict::Opened),
        ("10.0.0.4", Verdict::Refused),
        ("10.0.0.6", Verdict::Refused),
        ("127.0.0.1", Verdict::Refused),
        // Written as another kind of address it is another address.
        ("::ffff:192.168.1.1", Verdict::Refused),
        ("64:ff9b::192.168.1.1", Verdict::Refused),
        ("2002:c0a8:101::1", Verdict::Refused),
    ] {
        assert_eq!(judge(&allowed, ip, None), expected, "{ip}");
    }
}

#[test]
fn a_name_opens_private_addresses_for_itself_and_those_below_it() {
    let allowed = list("home.example, *.LAN, bücher.internal");
    for (name, expected) in [
        ("home.example", Verdict::Opened),
        ("home.example.", Verdict::Opened),
        ("nas.home.example", Verdict::Opened),
        ("a.b.home.example", Verdict::Opened),
        ("myhome.example", Verdict::Refused),
        ("home.example.org", Verdict::Refused),
        ("nas.lan", Verdict::Opened),
        ("lan", Verdict::Refused),
        ("nas.wlan", Verdict::Refused),
        ("xn--bcher-kva.internal", Verdict::Opened),
        ("example.org", Verdict::Refused),
    ] {
        assert_eq!(
            judge(&allowed, "192.168.1.5", Some(name)),
            expected,
            "{name}"
        );
    }
    assert_eq!(judge(&allowed, "192.168.1.5", None), Verdict::Refused);
    // The name of a machine at home is no reason to talk to this one.
    for ip in [
        "127.0.0.1",
        "::1",
        "0.0.0.0",
        "::",
        "::ffff:192.168.1.5",
        "224.0.0.1",
    ] {
        assert_eq!(
            judge(&allowed, ip, Some("nas.lan")),
            Verdict::Refused,
            "{ip}"
        );
    }
    let public = judge(&allowed, "93.184.216.34", Some("nas.lan"));
    assert_eq!(public, Verdict::Public);
}

#[test]
fn every_address_is_every_one_but_those_with_credentials() {
    let every = list("every-address");
    for ip in [
        "127.0.0.1",
        "::1",
        "10.0.0.1",
        "0.0.0.0",
        "::ffff:127.0.0.1",
        "fd00::1",
    ] {
        assert_eq!(judge(&every, ip, None), Verdict::Opened, "{ip}");
    }
    assert_eq!(judge(&every, "93.184.216.34", None), Verdict::Public);
    // However much is allowed around them.
    let wide = "every-address, 0.0.0.0/0, ::/0, 169.254.0.0/16, 100.64.0.0/10, cloud.internal";
    for allowed in [every, list(wide)] {
        for ip in CREDENTIALS {
            let name = Some("cloud.internal");
            assert_eq!(judge(&allowed, ip, name), Verdict::Refused, "{ip}");
        }
    }
    for ip in CREDENTIALS {
        assert_eq!(judge(&list(ip), ip, None), Verdict::Opened, "{ip}");
    }
    let one = list("169.254.169.254");
    for other in ["169.254.169.253", "169.254.170.2", "::ffff:169.254.169.254"] {
        assert_eq!(judge(&one, other, None), Verdict::Refused, "{other}");
    }
}

#[test]
fn the_servers_own_network_is_not_public_to_it() {
    let nothing = Allowed::default();
    let own = |own: &str, ip: &str, allowed: &Allowed| {
        allowed.judge(ip.parse().unwrap(), Some("nas.example"), own.parse().ok())
    };
    for (from, ip, expected) in [
        ("198.96.1.2", "198.96.1.2", Verdict::Refused),
        ("198.96.1.2", "198.96.1.9", Verdict::Refused),
        ("198.96.1.2", "198.96.2.9", Verdict::Public),
        ("2a02:810:1:2::3", "2a02:810:1:7::9", Verdict::Refused),
        ("2a02:810:1:2::3", "2a02:810:2:7::9", Verdict::Public),
        ("192.168.1.2", "93.184.216.34", Verdict::Public),
    ] {
        assert_eq!(own(from, ip, &nothing), expected, "{from} {ip}");
    }
    for allowed in ["2a02:810:1::/48", "nas.example", "every-address"] {
        let found = own("2a02:810:1:2::3", "2a02:810:1:7::9", &list(allowed));
        assert_eq!(found, Verdict::Opened, "{allowed}");
    }
}

#[test]
fn a_name_is_only_looked_up_if_it_can_lead_anywhere() {
    for (allowed, name, expected) in [
        ("", "example.org", Some("example.org.")),
        ("", "example.org.", Some("example.org.")),
        ("", "db", None),
        ("", "localhost", None),
        ("", "nas.lan", None),
        ("", "zettel.svc.cluster.local", None),
        ("192.168.0.0/16", "nas.lan", Some("nas.lan.")),
        ("192.168.0.0/16", "nas", None),
        ("nas", "nas", Some("nas")),
        ("*.lan", "nas.lan", Some("nas.lan.")),
        ("*.lan", "nas.local", None),
        ("every-address", "db", Some("db")),
    ] {
        let found = list(allowed).lookup(name);
        assert_eq!(found.as_deref(), expected, "{allowed:?} {name}");
    }
}

#[test]
fn what_is_no_entry_is_named() {
    for bad in [
        "192.168.0.0/33",
        "192.168.0/16",
        "*",
        "*.",
        "nas.*",
        "https://nas.lan",
        "nas.lan:8080",
        "nas.lan/path",
        "ana@nas.lan",
        "every address",
        "nas lan",
        "127.1",
    ] {
        let error = format!("10.0.0.0/8, {bad}").parse::<Allowed>().unwrap_err();
        assert!(
            error.to_string().starts_with(&format!("{bad:?} is not")),
            "{error}"
        );
    }
}
