use super::*;

fn list(text: &str) -> Allowed {
    text.parse().unwrap()
}

/// Unwrapped, as the door hands every address to the list.
fn at(ip: &str, port: u16) -> SocketAddr {
    SocketAddr::new(crate::unwrapped(ip.parse().unwrap()), port)
}

/// On the port of `http`.
fn judge(allowed: &Allowed, ip: &str, name: Option<&str>) -> Verdict {
    allowed.judge(at(ip, 80), name, None)
}

const CREDENTIALS: [&str; 15] = [
    "169.254.169.254",
    "169.254.170.2",
    "100.100.100.200",
    "168.63.129.16",
    "192.0.0.192",
    "fd00:ec2::254",
    "fd00:ec2::23",
    "fd00:42::42",
    "::ffff:169.254.169.254",
    "64:ff9b::169.254.169.254",
    // Where a network of its own puts the other address: after 48, 56 and 64 bits.
    "64:ff9b:1:a9fe:a9:fe00::",
    "64:ff9b:1:a9:fe:a9fe::",
    "64:ff9b:1:0:a9:fea9:fe00:0",
    // Teredo, with it as the server.
    "2001:0:a9fe:a9fe::1",
    "fe80::1",
];

/// This machine, which only an entry of its own opens.
const THIS_MACHINE: [&str; 8] = [
    "127.0.0.1",
    "127.8.9.10",
    "::1",
    "0.0.0.0",
    "0.1.2.3",
    "::",
    "::ffff:127.0.0.1",
    "2002:7f00:1::1",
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
        // Teredo, with a listed address in it, turned over as it is for its user.
        ("2001:0:102:304::3f57:fefe", Verdict::Refused),
        // The same address, as a program writes it where only IPv6 fits.
        ("::ffff:192.168.1.1", Verdict::Opened),
        // Inside of another kind of address it is another address, and no entry is about that one.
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
        "64:ff9b::192.168.1.5",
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

/// Where credentials are given out, and this machine with the server's own port and whatever else listens on it.
#[test]
fn every_address_is_every_one_but_those_that_only_an_entry_of_their_own_opens() {
    let every = list("every-address");
    for ip in [
        "10.0.0.1",
        "fd00::1",
        "::ffff:10.0.0.1",
        "100.64.0.1",
        "224.0.0.1",
    ] {
        assert_eq!(judge(&every, ip, None), Verdict::Opened, "{ip}");
    }
    assert_eq!(judge(&every, "93.184.216.34", None), Verdict::Public);
    // However much is allowed around them.
    let wide = "every-address, 0.0.0.0/0, ::/0, 169.0.0.0/8, 126.0.0.0/7, 100.64.0.0/10, fd00::/8, 2001::/32, \
                64:ff9b:1::/48, cloud.internal, every-address:8080";
    for allowed in [every, list(wide)] {
        for ip in CREDENTIALS.iter().chain(&THIS_MACHINE) {
            for port in [80, 8080] {
                let found = allowed.judge(at(ip, port), Some("cloud.internal"), None);
                assert_eq!(found, Verdict::Refused, "{ip}:{port}");
            }
        }
    }
    for ip in CREDENTIALS.iter().chain(&THIS_MACHINE) {
        assert_eq!(judge(&list(ip), ip, None), Verdict::Opened, "{ip}");
    }
    let one = list("169.254.169.254, 127.0.0.1");
    for other in [
        "169.254.169.253",
        "169.254.170.2",
        "64:ff9b::169.254.169.254",
        "127.0.0.2",
        "::1",
    ] {
        assert_eq!(judge(&one, other, None), Verdict::Refused, "{other}");
    }
}

/// An address of the server's own is this machine as well: it is the one that the machine would ask from.
#[test]
fn the_servers_own_addresses_are_this_machine() {
    let own: IpAddr = "192.168.1.10".parse().unwrap();
    let judge = |allowed: &str, ip: &str| list(allowed).judge(at(ip, 80), None, Some(own));
    for allowed in ["every-address", "192.168.0.0/16", "0.0.0.0/0"] {
        assert_eq!(
            judge(allowed, "192.168.1.10"),
            Verdict::Refused,
            "{allowed}"
        );
        assert_eq!(judge(allowed, "192.168.1.11"), Verdict::Opened, "{allowed}");
    }
    assert_eq!(judge("192.168.1.10", "192.168.1.10"), Verdict::Opened);
}

/// Where web servers are, and no other port unless an entry names it: not the database, and not what listens beside
/// it.
#[test]
fn an_entry_opens_the_usual_ports_and_the_one_that_it_names() {
    let allowed = list(
        "192.168.0.0/16, 192.168.1.5:8123, 10.0.0.0/8:9000, [fd00::5]:8123, [fd00::/8]:3000, nas.lan:8096, \
         *.home.example:8443, 127.0.0.1:8080",
    );
    for (ip, name, port, expected) in [
        ("192.168.1.5", None, 80, Verdict::Opened),
        ("192.168.1.5", None, 443, Verdict::Opened),
        ("192.168.1.5", None, 8123, Verdict::Opened),
        ("192.168.1.6", None, 8123, Verdict::OtherPort),
        ("192.168.1.5", None, 5432, Verdict::OtherPort),
        ("192.168.1.5", None, 2375, Verdict::OtherPort),
        ("192.168.1.5", None, 6379, Verdict::OtherPort),
        ("192.168.1.5", None, 9200, Verdict::OtherPort),
        ("192.168.1.5", None, 22, Verdict::OtherPort),
        ("10.1.2.3", None, 9000, Verdict::Opened),
        ("10.1.2.3", None, 9001, Verdict::OtherPort),
        ("fd00::5", None, 8123, Verdict::Opened),
        ("fd00::6", None, 8123, Verdict::OtherPort),
        ("fd00::6", None, 3000, Verdict::Opened),
        ("172.16.0.9", Some("nas.lan"), 8096, Verdict::Opened),
        ("172.16.0.9", Some("nas.lan"), 8097, Verdict::OtherPort),
        ("172.16.0.9", Some("a.home.example"), 8443, Verdict::Opened),
        ("172.16.0.9", Some("home.example"), 8443, Verdict::Refused),
        ("172.16.0.9", Some("other.lan"), 80, Verdict::Refused),
        ("127.0.0.1", None, 8080, Verdict::Opened),
        ("127.0.0.1", None, 5432, Verdict::OtherPort),
        ("127.0.0.2", None, 8080, Verdict::Refused),
        // What is public keeps the rules of the internet, whatever the list says about its port.
        ("93.184.216.34", Some("nas.lan"), 8096, Verdict::Public),
    ] {
        let found = allowed.judge(at(ip, port), name, None);
        assert_eq!(found, expected, "{ip} {name:?} {port}");
    }
    let every = list("every-address, every-address:8123");
    for (port, expected) in [
        (443, Verdict::Opened),
        (8123, Verdict::Opened),
        (5432, Verdict::OtherPort),
    ] {
        assert_eq!(
            every.judge(at("10.0.0.1", port), None, None),
            expected,
            "{port}"
        );
    }
}

#[test]
fn the_servers_own_network_is_not_public_to_it() {
    let nothing = Allowed::default();
    let own = |own: &str, ip: &str, allowed: &Allowed| {
        allowed.judge(at(ip, 80), Some("nas.example"), own.parse().ok())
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
        ("127.0.0.1", "localhost", Some("localhost")),
        ("*.lan", "nas.lan", Some("nas.lan.")),
        ("*.home.arpa", "nas.home.arpa", Some("nas.home.arpa.")),
        ("nas.lan:8096", "nas.lan", Some("nas.lan.")),
        ("*.lan", "nas.local", None),
        ("every-address", "db", Some("db")),
    ] {
        let found = list(allowed).lookup(name);
        assert_eq!(found.as_deref(), expected, "{allowed:?} {name}");
    }
}

/// Each of these was read as something else once, and opened nothing or more than was written. All of the list
/// that they are in is refused, so a server does not start with one of them.
#[test]
fn a_list_with_a_wrong_entry_is_no_list() {
    for (bad, words) in [
        // More would be opened than is written.
        (
            "10.1.2.3/8",
            "write 10.0.0.0/8 for the range, or 10.1.2.3 for the one address",
        ),
        (
            "192.168.1.5/16",
            "write 192.168.0.0/16 for the range, or 192.168.1.5 for the one address",
        ),
        ("10.1.2.3/8:8080", "write 10.0.0.0/8 for the range"),
        ("fd00::1/8", "write fd00::/8 for the range"),
        // A word that would be a name which nobody has.
        ("Every-Address", "is one word"),
        ("EVERY-ADDRESS", "is one word"),
        ("everything", "is one word"),
        ("all", "is one word"),
        ("any", "is one word"),
        ("true", "is one word"),
        ("on", "is one word"),
        ("nas", "is one word"),
        ("lan", "is one word"),
        // Whoever has a name with that ending would reach every private address.
        ("com", "is one word"),
        ("*.com", "to every name with that ending"),
        ("*.org:8080", "to every name with that ending"),
        // Whoever holds a range of addresses answers for its names below `in-addr.arpa` and `ip6.arpa`.
        ("*.arpa", "to every name with that ending"),
        ("*.ARPA:8096", "to every name with that ending"),
        ("192.168.1.x", "is not an address such as"),
        ("1.lan", "is not an address such as"),
        (".", "is not an address such as"),
        ("..", "is not an address such as"),
        ("-", "is not an address such as"),
        ("_", "is not an address such as"),
        ("a..b", "is not an address such as"),
        ("home.example.", "is not an address such as"),
        ("192.168.0.0/33", "is not an address such as"),
        ("192.168.0/16", "is not an address such as"),
        ("*", "is not an address such as"),
        ("*.", "is not an address such as"),
        ("nas.*", "is not an address such as"),
        ("https://nas.lan", "is not an address such as"),
        ("http://nas.lan:8080", "is not an address such as"),
        ("nas.lan/path", "is not an address such as"),
        ("ana@nas.lan", "is not an address such as"),
        ("every address", "is not an address such as"),
        ("nas lan", "is not an address such as"),
        ("127.1", "is not an address such as"),
        ("nas.lan:", "is not an address such as"),
        ("nas.lan:0", "is not an address such as"),
        ("nas.lan:65536", "is not an address such as"),
        ("nas.lan:http", "is not an address such as"),
        (":8080", "is not an address such as"),
        ("[nas.lan]:8080", "is not an address such as"),
        ("[fd00::5]8080", "is not an address such as"),
        ("[fd00::5", "is not an address such as"),
        ("fd00::zz", "is not an address such as"),
        // A port is written with its digits and nothing else.
        ("10.0.0.5:+80", "is not an address such as"),
        ("10.0.0.5:080", "is not an address such as"),
        ("[fd00::5]:+80", "is not an address such as"),
        // One address, which looks like another one with a port. Brackets say which.
        (
            "fd00::5:8123",
            "Write [fd00::5:8123] for the one address, or [fd00::5]:8123 for the port",
        ),
        ("2001:db8::1:80", "or [2001:db8::1]:80 for the port"),
        ("::ffff:8080", "or [::ffff]:8080 for the port"),
        // Every address in it opens only by an entry of its own, so the range would open nothing.
        ("127.0.0.0/8", "opens nothing"),
        ("127.0.0.0/8:8096", "opens nothing"),
        ("127.0.0.0/24", "opens nothing"),
        ("0.0.0.0/8", "opens nothing"),
        ("169.254.0.0/16", "opens nothing"),
        ("169.254.169.0/24", "opens nothing"),
        ("fe80::/10", "opens nothing"),
        ("fe80::/64", "opens nothing"),
        ("[fe80::/10]:8080", "opens nothing"),
        ("fd00:ec2::/32", "opens nothing"),
        ("fd00:ec2::/64", "opens nothing"),
    ] {
        let error = format!("10.0.0.0/8, {bad}").parse::<Allowed>().unwrap_err();
        let error = error.to_string();
        let names_it = error.starts_with(&format!("{bad:?} "))
            || error.starts_with(&format!(
                "{:?} ",
                bad.rsplit_once(':').map_or(bad, |(place, _)| place)
            ));
        assert!(names_it && error.contains(words), "{bad}: {error}");
    }
}

#[test]
fn what_is_an_entry_is_read() {
    let all = "192.168.0.0/16, 10.0.0.5, fd00::/8, ::1, 192.168.1.5:8123, 10.0.0.0/8:9000, [fd00::5]:8123, [fd00::5], \
               [fd00::/8]:3000, home.example, Home.Example, *.home.example, a_b.home.example, 1.home.example, \
               nas.lan:8096, *.lan, *.LAN, *.internal:8080, *.co.uk, every-address, every-address:8123, \
               [fd00::5:8123], [fd00::5:8123]:80, fd00::5:8a23, fd00:1:2:3:4:5:6:7, 127.0.0.1, 127.0.0.1:8096, \
               169.254.169.254, fe80::1, 126.0.0.0/7, 169.0.0.0/8, 0.0.0.0/0, ::/0, 10.0.0.5:80";
    assert!(all.parse::<Allowed>().is_ok());
    for entry in all.split(',') {
        assert!(entry.trim().parse::<Allowed>().is_ok(), "{entry}");
    }
}
