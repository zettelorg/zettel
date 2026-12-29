use super::*;

const PUBLIC: [&str; 14] = [
    "1.1.1.1",
    "8.8.8.8",
    "9.255.255.255",
    "11.0.0.0",
    "93.184.216.34",
    "100.63.255.255",
    "100.128.0.0",
    "172.15.255.255",
    "172.32.0.0",
    "192.167.255.255",
    "223.255.255.255",
    "2606:2800:220:1:248:1893:25c8:1946",
    "2a00:1450:4001:80e::200e",
    // NAT64 of a public address.
    "64:ff9b::5db8:d822",
];

const THIS_MACHINE: [&str; 4] = ["127.0.0.1", "127.0.0.0", "127.255.255.255", "::1"];

const PRIVATE: [&str; 11] = [
    "10.0.0.1",
    "10.255.255.255",
    "100.64.0.0",
    "100.127.255.255",
    "172.16.0.1",
    "172.31.255.255",
    "192.168.0.1",
    "192.168.255.255",
    "fc00::1",
    "fd00:ec2::254",
    "fdff:ffff::1",
];

const ELSEWHERE: [&str; 42] = [
    "0.0.0.0",
    "0.1.2.3",
    // Where clouds give out the credentials of a machine.
    "169.254.169.254",
    "169.254.0.0",
    "168.63.129.16",
    "192.0.0.1",
    "192.0.2.1",
    "192.31.196.1",
    "192.52.193.1",
    "192.88.99.1",
    "192.175.48.1",
    "198.18.0.1",
    "198.19.255.255",
    "198.51.100.1",
    "203.0.113.1",
    "224.0.0.1",
    "239.255.255.250",
    "240.0.0.1",
    "255.255.255.255",
    "::",
    // An address of IPv4 inside of one of IPv6, in every way in which a network takes it out again.
    "::ffff:169.254.169.254",
    "::ffff:0:127.0.0.1",
    "::127.0.0.1",
    "::7f00:1",
    "64:ff9b::127.0.0.1",
    "64:ff9b::10.0.0.1",
    "64:ff9b::169.254.169.254",
    "64:ff9b:1::10.0.0.1",
    "2002:7f00:1::",
    "2002:a00:1::1",
    "2001:0:7f00:1::1",
    "2001:10::1",
    "2001:20::1",
    "2001:db8::1",
    "2620:4f:8000::1",
    "3fff::1",
    "fe80::1",
    "febf::1",
    "fec0::1",
    "ff02::1",
    "100::1",
    "4000::1",
];

fn place(text: &str) -> Place {
    Place::of(text.parse().unwrap())
}

/// `::ffff:a.b.c.d` is how a program writes an address of IPv4 where only IPv6 fits. The system connects to
/// `a.b.c.d`, so that is what it is, to every question.
#[test]
fn an_address_of_ipv4_written_as_one_of_ipv6_is_that_address() {
    for (written, held) in [
        ("::ffff:127.0.0.1", "127.0.0.1"),
        ("::ffff:10.0.0.1", "10.0.0.1"),
        ("::ffff:169.254.169.254", "169.254.169.254"),
        ("::ffff:93.184.216.34", "93.184.216.34"),
        ("::ffff:5db8:d822", "93.184.216.34"),
    ] {
        let (ip, held): (IpAddr, IpAddr) = (written.parse().unwrap(), held.parse().unwrap());
        assert_eq!(unwrapped(ip), held, "{written}");
        assert_eq!(Place::of(ip), Place::of(held), "{written}");
        assert_eq!(inside(ip), [held], "{written}");
        let url: Url = format!("http://[{written}]/").parse().unwrap();
        assert_eq!(Place::of_url(&url), Some(Place::of(held)), "{written}");
    }
    // The other forms are addresses of IPv6 to the system. A network may take them apart: `inside` says how.
    for other in [
        "::ffff:0:127.0.0.1",
        "::127.0.0.1",
        "64:ff9b::10.0.0.1",
        "2002:7f00:1::",
        "10.0.0.1",
        "fd00::1",
    ] {
        let ip: IpAddr = other.parse().unwrap();
        assert_eq!(unwrapped(ip), ip, "{other}");
    }
}

#[test]
fn every_range_leads_where_it_does() {
    for (expected, texts) in [
        (Place::Public, &PUBLIC[..]),
        (Place::ThisMachine, &THIS_MACHINE),
        (Place::Private, &PRIVATE),
        (Place::Elsewhere, &ELSEWHERE),
    ] {
        for text in texts {
            assert_eq!(place(text), expected, "{text}");
        }
    }
}

/// The standard library has some of the ranges as well. Whatever it knows to be special, nobody connects to here.
#[test]
fn nothing_is_public_that_the_standard_library_knows_better() {
    // Steps that meet every /16, and other last numbers each time.
    for bits in (0..=u32::MAX).step_by(2039) {
        let ip = Ipv4Addr::from_bits(bits);
        let is_special = ip.is_private()
            || ip.is_loopback()
            || ip.is_link_local()
            || ip.is_multicast()
            || ip.is_broadcast()
            || ip.is_unspecified()
            || ip.is_documentation();
        assert!(
            !(is_special && Place::of(ip.into()) == Place::Public),
            "{ip}"
        );
    }
}

#[test]
fn a_number_is_the_same_however_it_is_written() {
    for host in [
        "127.0.0.1",
        "127.1",
        "2130706433",
        "0x7f000001",
        "0x7f.0.0.1",
        "0177.0.0.1",
        "017700000001",
        "127.0.0.1.",
        "%31%32%37.0.0.1",
        "１２７.0.0.1",
        "[::1]",
        "[0:0:0:0:0:0:0:1]",
        "localhost",
        "LOCALHOST",
    ] {
        let url = Url::parse(&format!("https://{host}/")).unwrap();
        assert_eq!(Place::of_url(&url), Some(Place::ThisMachine), "{host}");
    }
    for host in ["2852039166", "0xa9fea9fe", "[::ffff:a9fe:a9fe]"] {
        let url = Url::parse(&format!("https://{host}/")).unwrap();
        assert_eq!(Place::of_url(&url), Some(Place::Elsewhere), "{host}");
    }
    // The name of somebody's server, whatever stands in it.
    for host in ["127.0.0.1.example.org", "localhost.example.org"] {
        let url = Url::parse(&format!("https://{host}/")).unwrap();
        assert_eq!(Place::of_url(&url), None, "{host}");
    }
}

#[test]
fn credentials_are_known_in_every_form() {
    for text in [
        "169.254.169.254",
        "169.254.170.2",
        "169.254.0.1",
        "100.100.100.200",
        "168.63.129.16",
        "192.0.0.192",
        "fd00:ec2::254",
        "fd20:ce::254",
        "fe80::1",
        "fe80::a9fe:a9fe",
        "::ffff:169.254.169.254",
        "::ffff:0:169.254.169.254",
        "::169.254.169.254",
        "64:ff9b::169.254.169.254",
        "64:ff9b:1::169.254.169.254",
        "64:ff9b:1:a9fe:a9:fe00::",
        "64:ff9b:1:a9:fe:a9fe::",
        "64:ff9b:1:0:a9:fea9:fe00:0",
        "64:ff9b:1:6464:64:c800::",
        "2002:a9fe:a9fe::1",
        // Teredo: the server of the tunnel, and its user, whose address is turned over.
        "2001:0:a9fe:a9fe::1",
        "2001:0:102:304::5601:5601",
        "fd00:ec2::23",
        "fd00:42::42",
        "fd12::5efe:169.254.169.254",
        "fd12::200:5efe:169.254.169.254",
        "::ffff:100.100.100.200",
    ] {
        assert!(gives_out_credentials(text.parse().unwrap()), "{text}");
    }
    for text in PUBLIC.iter().chain(&THIS_MACHINE).chain(&PRIVATE) {
        let is_one = *text == "fd00:ec2::254";
        let found = gives_out_credentials(text.parse().unwrap());
        assert_eq!(found, is_one, "{text}");
    }
}

#[test]
fn this_machine_is_known_in_every_form() {
    for text in [
        "127.0.0.1",
        "127.255.255.255",
        "::1",
        "0.0.0.0",
        "0.1.2.3",
        "::",
        "::ffff:127.0.0.1",
        "::ffff:0:127.0.0.1",
        "::127.0.0.1",
        "::ffff:0.0.0.0",
        "64:ff9b::127.0.0.1",
        "64:ff9b:1:7f00:0:100::",
        "2002:7f00:1::",
        "2001:0:7f00:1::1",
        "2001:0:102:304::80ff:fffe",
    ] {
        assert!(is_this_machine(text.parse().unwrap()), "{text}");
    }
    for text in PUBLIC.iter().chain(&PRIVATE) {
        assert!(!is_this_machine(text.parse().unwrap()), "{text}");
    }
}

#[test]
fn neighbours_share_the_beginning_of_their_address() {
    for (one, other, expected) in [
        ("198.96.1.2", "198.96.1.200", true),
        ("198.96.1.2", "198.96.2.2", false),
        ("2a02:810:1:2::3", "2a02:810:1:ff00::9", true),
        ("2a02:810:1:2::3", "2a02:810:2:2::3", false),
        ("198.96.1.2", "::ffff:198.96.1.2", false),
    ] {
        let (one, other) = (one.parse().unwrap(), other.parse().unwrap());
        assert_eq!(are_neighbours(one, other), expected, "{one} {other}");
        assert_eq!(are_neighbours(other, one), expected, "{other} {one}");
    }
}

#[test]
fn names_of_a_network_of_its_own_are_known() {
    for name in [
        "example.org",
        "a.b.example.org.",
        "xn--bcher-kva.example.com",
        // Looked up on the internet: whoever holds the range answers for it.
        "1.0.0.127.in-addr.arpa",
        "1.0.0.0.ip6.arpa.",
        "box.arpa",
        "nothome.arpa",
        "home.arpa.example.org",
        "lan.example.org",
    ] {
        assert!(may_be_public(name), "{name}");
    }
    for name in [
        "",
        ".",
        "db",
        "db.",
        "localhost",
        "a.localhost",
        "printer.local",
        "PRINTER.LOCAL",
        "metadata.google.internal",
        "zettel.svc.cluster.local",
        "nas.lan",
        "nas.home.arpa",
        "home.arpa",
        "NAS.Home.Arpa.",
        "arpa",
        "lan",
        "x.onion",
    ] {
        assert!(!may_be_public(name), "{name:?}");
    }
}
