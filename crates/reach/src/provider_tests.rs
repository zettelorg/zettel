use super::*;
use crate::{Own, Refusal, Rules, Schemes, Trail};

const SITE: &str = "93.184.216.34";

fn read(address: &str) -> Result<Provider, NoProvider> {
    Provider::read(&address.parse().unwrap())
}

fn side(address: &str) -> Result<Side, NoProvider> {
    read(address).map(|provider| provider.side())
}

/// What the door says to the provider at `address`, whose name leads to `found`.
fn admit(address: &str, found: &[&str]) -> Result<Vec<SocketAddr>, Shut> {
    let found: Vec<IpAddr> = found.iter().map(|ip| ip.parse().unwrap()).collect();
    let open = read(address).unwrap().admit(&found)?;
    Ok(open.into_iter().map(AtProvider::address).collect())
}

fn at(ip: &str, port: u16) -> SocketAddr {
    SocketAddr::new(ip.parse().unwrap(), port)
}

#[test]
fn a_name_is_of_the_own_network_if_no_name_of_the_internet_ends_like_it() {
    for own in [
        "http://localhost:11434/v1",
        "http://ollama:11434/v1",
        "http://ollama.:11434/v1",
        "http://ollama.ai.svc.cluster.local/v1",
        "http://box.lan/v1",
        "http://box.home/v1",
        "http://box.home.arpa/v1",
        "http://box.internal/v1",
        "http://box.intranet/v1",
        "http://models.corp:11434/v1",
        "http://box.localdomain/v1",
        "http://BOX.Test/v1",
    ] {
        assert_eq!(side(own), Ok(Side::OwnNetwork), "{own}");
    }
    for outside in [
        "https://api.example.org/v1",
        "https://localhost.example.org/v1",
        "https://lan.example.org/v1",
        "https://corp.example.org:8443/v1",
        // Of `.arpa` only `home.arpa` is nobody's: whoever holds a range answers for its names below this one.
        "https://4.3.2.1.in-addr.arpa:11434/v1",
        "https://box.arpa/v1",
        "https://home.arpa.example.org/v1",
        "https://nothome.arpa/v1",
    ] {
        assert_eq!(side(outside), Ok(Side::Outside), "{outside}");
        let plain = outside.replacen("https", "http", 1);
        assert_eq!(side(&plain), Err(NoProvider::NeedsHttps), "{plain}");
    }
}

#[test]
fn a_number_is_of_the_own_network_if_it_is_private_or_this_machine() {
    for own in [
        "http://127.0.0.1:11434/",
        "http://2130706433/",
        "http://10.1.2.3/",
        "http://172.16.0.9/",
        "http://192.168.1.5/",
        "http://100.64.0.1/",
        "http://[::1]/",
        "http://[fd12::1]/",
        "http://[::ffff:192.168.1.5]/",
    ] {
        assert_eq!(side(own), Ok(Side::OwnNetwork), "{own}");
    }
    // Public ones, ranges that are kept for something else, and a private address that is written inside of another
    // one: only the system's own way of writing IPv4 as IPv6 is read as the address inside.
    for outside in [
        "93.184.216.34",
        "100.128.0.1",
        "198.18.0.5",
        "192.0.2.1",
        "240.0.0.1",
        "[2606:2800:220:1::1]",
        "[2001:db8::1]",
        "[64:ff9b::5db8:d822]",
        "[64:ff9b:1::5db8:d822]",
        "[64:ff9b::192.168.1.5]",
        "[64:ff9b:1::192.168.1.5]",
        "[2002:c0a8:105::1]",
        "[::192.168.1.5]",
        "[::ffff:0:192.168.1.5]",
        "[::ffff:93.184.216.34]",
    ] {
        let secure = format!("https://{outside}:8443/v1");
        assert_eq!(side(&secure), Ok(Side::Outside), "{secure}");
        let plain = format!("http://{outside}/v1");
        assert_eq!(side(&plain), Err(NoProvider::NeedsHttps), "{plain}");
    }
}

/// Where clouds give out credentials, in every form that the tables know, and where nobody is. `https` and a port
/// change nothing about it.
#[test]
fn no_provider_is_where_clouds_give_out_credentials_or_where_nobody_is() {
    for never in [
        "169.254.169.254",
        "169.254.0.1",
        "100.100.100.200",
        "168.63.129.16",
        "192.0.0.192",
        "2852039166",
        "0xa9.0xfe.0xa9.0xfe",
        "[fe80::1]",
        "[fd00:ec2::254]",
        "[fd00:ec2::23]",
        "[fd00:42::42]",
        "[fd20:ce::254]",
        "[::ffff:169.254.169.254]",
        "[::ffff:a9fe:a9fe]",
        "[::a9fe:a9fe]",
        "[64:ff9b::a9fe:a9fe]",
        "[64:ff9b:1::a9fe:a9fe]",
        "[2002:a9fe:a9fe::1]",
        "[2001:0:a9fe:a9fe::1]",
        "[2001:db8::5efe:a9fe:a9fe]",
        "0.0.0.0",
        "0",
        "0.1.2.3",
        "[::]",
        "[::ffff:0.0.0.0]",
        "224.0.0.1",
        "239.255.255.250",
        "255.255.255.255",
        "[ff02::1]",
    ] {
        for address in [
            format!("http://{never}/"),
            format!("https://{never}:8443/v1"),
        ] {
            assert_eq!(side(&address), Err(NoProvider::NobodyThere), "{address}");
        }
    }
}

#[test]
fn only_http_and_https_are_addresses_of_a_provider() {
    for address in ["ftp://example.org/", "file:///etc/passwd", "unix:/run/x"] {
        assert_eq!(side(address), Err(NoProvider::NotAnAddress), "{address}");
    }
}

/// What comes out is what was looked at, with the port that was entered, and nothing else.
#[test]
fn the_addresses_that_were_looked_at_are_the_ones_to_connect_to() {
    let open = admit("https://llm.example.org:8443/v1", &[SITE, "1.1.1.1"]);
    assert_eq!(open, Ok(vec![at(SITE, 8443), at("1.1.1.1", 8443)]));
    let open = admit("http://ollama:11434/v1", &["10.0.0.5", "fd12::5"]);
    assert_eq!(open, Ok(vec![at("10.0.0.5", 11434), at("fd12::5", 11434)]));
    // The usual ports where none is entered, and nothing for a name that leads nowhere.
    assert_eq!(
        admit("https://llm.example.org/", &[SITE]),
        Ok(vec![at(SITE, 443)])
    );
    assert_eq!(
        admit("http://box.lan/", &["10.0.0.5"]),
        Ok(vec![at("10.0.0.5", 80)])
    );
    assert_eq!(admit("https://llm.example.org/", &[]), Ok(vec![]));
}

/// A name that was entered as one of the own network leads to machines of it, every one of them: people were told
/// that their text stays there, and `http` is not encrypted.
#[test]
fn a_name_of_the_own_network_leads_nowhere_else() {
    for (found, shut) in [
        ([SITE, "10.0.0.5"], Shut::LeadsElsewhere),
        (["10.0.0.5", SITE], Shut::LeadsElsewhere),
        (["10.0.0.5", "2606:2800:220:1::1"], Shut::LeadsElsewhere),
        (["127.0.0.1", "198.18.0.5"], Shut::LeadsElsewhere),
        // What a network without IPv4 makes of an address of IPv4, also of a private one.
        (["10.0.0.5", "64:ff9b::10.0.0.6"], Shut::LeadsElsewhere),
        (["10.0.0.5", "2002:c0a8:105::1"], Shut::LeadsElsewhere),
        (["10.0.0.5", "::10.0.0.6"], Shut::LeadsElsewhere),
        (["10.0.0.5", "169.254.169.254"], Shut::NobodyThere),
        (["10.0.0.5", "fd00:ec2::254"], Shut::NobodyThere),
        (["10.0.0.5", "0.0.0.0"], Shut::NobodyThere),
        // Where no provider can be is said before what only leads elsewhere, at either place.
        ([SITE, "169.254.169.254"], Shut::NobodyThere),
        (["169.254.169.254", SITE], Shut::NobodyThere),
    ] {
        for address in [
            "http://ollama:11434/",
            "https://box.lan/",
            "http://localhost/",
        ] {
            let open = admit(address, &found);
            assert_eq!(open, Err(shut), "{address} {found:?}");
        }
    }
    let open = admit("http://ollama:11434/", &["127.0.0.1", "::1", "100.64.0.7"]);
    assert_eq!(open.map(|open| open.len()), Ok(3));
}

/// The first difference: a name of the internet may lead into the network of the server. Whoever answers for it
/// still cannot send the key to where clouds give out credentials, or to nobody.
#[test]
fn a_name_of_the_internet_leads_anywhere_but_to_where_no_provider_is() {
    let address = "https://llm.example.org/v1";
    for found in [
        [SITE, "10.0.0.5"],
        ["192.168.1.5", "fd12::5"],
        ["127.0.0.1", "::1"],
        ["198.18.0.5", "64:ff9b::5db8:d822"],
        ["64:ff9b:1::5db8:d822", "2001:db8::1"],
    ] {
        let open = admit(address, &found);
        assert_eq!(open.map(|open| open.len()), Ok(2), "{found:?}");
    }
    for never in [
        "169.254.169.254",
        "::ffff:169.254.169.254",
        "64:ff9b::a9fe:a9fe",
        "2002:a9fe:a9fe::1",
        "100.100.100.200",
        "168.63.129.16",
        "192.0.0.192",
        "fe80::1",
        "fd00:ec2::23",
        "fd00:42::42",
        "0.0.0.0",
        "::",
        "224.0.0.1",
        "255.255.255.255",
        "ff02::1",
    ] {
        for found in [[SITE, never], [never, SITE]] {
            let open = admit(address, &found);
            assert_eq!(open, Err(Shut::NobodyThere), "{found:?}");
        }
    }
}

/// `::ffff:a.b.c.d` is the address of IPv4 to the system, so it is that one here: for the side, for the door, and
/// for what is connected to.
#[test]
fn an_address_of_ipv4_written_as_one_of_ipv6_is_that_address() {
    let open = admit("http://ollama:11434/", &["::ffff:10.0.0.5"]);
    assert_eq!(open, Ok(vec![at("10.0.0.5", 11434)]));
    let open = admit(
        "http://[::ffff:192.168.1.5]:11434/",
        &["::ffff:192.168.1.5"],
    );
    assert_eq!(open, Ok(vec![at("192.168.1.5", 11434)]));
    let open = admit("http://ollama:11434/", &["::ffff:93.184.216.34"]);
    assert_eq!(open, Err(Shut::LeadsElsewhere));
    let open = admit("https://llm.example.org/", &["::ffff:93.184.216.34"]);
    assert_eq!(open, Ok(vec![at(SITE, 443)]));
}

/// A number is judged when it is read, since nobody is asked for it. The door says the same about it.
#[test]
fn the_door_takes_every_number_that_was_read_and_no_other() {
    for number in [
        "127.0.0.1",
        "10.0.0.5",
        "[::1]",
        "[fd12::1]",
        "[::ffff:192.168.1.5]",
        SITE,
        "198.18.0.5",
        "[64:ff9b::192.168.1.5]",
        "[2002:c0a8:105::1]",
    ] {
        let address = format!("https://{number}:8443/");
        let ip = number.trim_matches(['[', ']']);
        let expected = at(ip, 8443);
        let expected = SocketAddr::new(crate::unwrapped(expected.ip()), 8443);
        assert_eq!(admit(&address, &[ip]), Ok(vec![expected]), "{address}");
    }
    // What is no provider's number is not taken as the address of a name either, on either side.
    for never in ["169.254.169.254", "fd00:ec2::254", "0.0.0.0", "ff02::1"] {
        for address in ["https://llm.example.org/", "http://ollama/"] {
            assert_eq!(admit(address, &[never]), Err(Shut::NobodyThere));
        }
    }
}

/// Nobody is asked for a number, so nobody can say that it has another one: not one of the own network for a public
/// one, and not a second one of this machine.
#[test]
fn a_number_has_that_number_alone() {
    for (address, found) in [
        ("https://93.184.216.34:6379/", vec!["192.168.1.9"]),
        ("https://93.184.216.34:6379/", vec![SITE, "127.0.0.1"]),
        ("https://93.184.216.34/", vec!["1.1.1.1"]),
        ("http://10.0.0.5:11434/", vec!["10.0.0.6"]),
        ("http://127.0.0.1:11434/", vec!["127.0.0.1", "127.0.0.2"]),
        ("http://[::1]:11434/", vec!["127.0.0.1"]),
        ("http://[fd12::1]/", vec!["fd12::2", "fd12::1"]),
    ] {
        let open = admit(address, &found);
        assert_eq!(open, Err(Shut::LeadsElsewhere), "{address} {found:?}");
    }
    let open = admit("http://10.0.0.5/", &["10.0.0.5", "169.254.169.254"]);
    assert_eq!(open, Err(Shut::NobodyThere));
    // The same number, however it is written.
    let open = admit("http://10.0.0.5:11434/", &["::ffff:10.0.0.5", "10.0.0.5"]);
    assert_eq!(open.map(|open| open.len()), Ok(2));
}

/// The third difference. The list of the admin is for the addresses of strangers: a provider needs no entry in it,
/// and no entry opens for a provider what is never one.
#[test]
fn the_list_of_the_admin_is_not_asked_and_opens_nothing() {
    let target = |address: &str| Target::read(&address.parse().unwrap()).unwrap();
    let no_way = |_: SocketAddr| Own::NoWay;
    // Nothing is listed, and a stranger's link does not get into the own network. A provider does.
    let nothing = Rules::default();
    let home: IpAddr = "10.0.0.5".parse().unwrap();
    let link = target("http://ollama.lan:11434/");
    let for_a_link = nothing.admit(&link, Trail::Plain, &[home], &no_way);
    assert_eq!(for_a_link, Err(Refusal::NotAllowed));
    let open = admit("http://ollama.lan:11434/", &["10.0.0.5"]);
    assert_eq!(open, Ok(vec![at("10.0.0.5", 11434)]));
    // An entry of its own opens where a cloud gives out credentials to a link. To a provider, nothing does.
    let listed = "169.254.169.254:8443, every-address".parse().unwrap();
    let listed = Rules::new(Schemes::HttpToo, listed, Vec::new());
    let cloud: IpAddr = "169.254.169.254".parse().unwrap();
    let link = target("https://metadata.example.org:8443/");
    let for_a_link = listed.admit(&link, Trail::Plain, &[cloud], &no_way);
    assert_eq!(for_a_link.map(|open| open.len()), Ok(1));
    let open = admit("https://metadata.example.org:8443/", &["169.254.169.254"]);
    assert_eq!(open, Err(Shut::NobodyThere));
    assert_eq!(
        side("https://169.254.169.254:8443/"),
        Err(NoProvider::NobodyThere)
    );
    // What the admin refuses to links is not asked either: a provider is where the admin of the server entered it.
    let refused = Rules::new(
        Schemes::HttpToo,
        "every-address".parse().unwrap(),
        crate::ranges("10.0.0.0/8").unwrap(),
    );
    let link = target("http://ollama.lan/");
    let for_a_link = refused.admit(&link, Trail::Plain, &[home], &no_way);
    assert_eq!(for_a_link, Err(Refusal::NotAllowed));
}

/// A network that reaches IPv4 through a prefix of its own has zeros where another prefix would have the address.
/// That is not the address that stands for none.
#[test]
fn zeros_inside_an_address_are_not_nobody() {
    for somebody in ["64:ff9b:1::5db8:d822", "64:ff9b::5db8:d822", "2001:db8::1"] {
        assert!(!crate::is_nobodys(somebody.parse().unwrap()), "{somebody}");
    }
    for nobody in [
        "0.0.0.0",
        "0.1.2.3",
        "::",
        "::ffff:0.0.0.0",
        "224.0.0.1",
        "255.255.255.255",
        "ff02::1",
    ] {
        assert!(crate::is_nobodys(nobody.parse().unwrap()), "{nobody}");
    }
    // What is kept for later is somebody's, as far as a provider goes.
    for kept in ["240.0.0.1", "254.255.255.255"] {
        assert!(!crate::is_nobodys(kept.parse().unwrap()), "{kept}");
    }
}
