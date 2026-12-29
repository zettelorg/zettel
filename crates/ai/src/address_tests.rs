use super::*;

fn parsed(raw: &str) -> Result<(String, String, Side), BadAddress> {
    let address = Address::parse(raw)?;
    Ok((
        address.as_str().to_owned(),
        address.origin(),
        address.side(),
    ))
}

#[test]
fn an_address_has_one_form_and_says_where_it_is() {
    for (raw, address, origin, side) in [
        (
            "https://api.example.org/v1/",
            "https://api.example.org/v1",
            "https://api.example.org",
            Side::Outside,
        ),
        (
            " HTTPS://API.Example.org:443 ",
            "https://api.example.org/",
            "https://api.example.org",
            Side::Outside,
        ),
        (
            "http://192.168.1.5:11434/v1",
            "http://192.168.1.5:11434/v1",
            "http://192.168.1.5:11434",
            Side::OwnNetwork,
        ),
        // As a browser reads them.
        (
            "http://2130706433:11434/v1",
            "http://127.0.0.1:11434/v1",
            "http://127.0.0.1:11434",
            Side::OwnNetwork,
        ),
    ] {
        let expected = (address.to_owned(), origin.to_owned(), side);
        assert_eq!(parsed(raw), Ok(expected), "{raw}");
    }
}

#[test]
fn plain_http_stays_in_the_own_network() {
    for own in [
        "http://localhost:11434/v1",
        "http://ollama:11434/v1",
        "http://ollama.ai.svc.cluster.local:11434/v1",
        "http://box.lan/v1",
        "http://box.home.arpa/v1",
        "http://10.1.2.3/v1",
        "http://100.64.0.1/v1",
        "http://[::1]/v1",
        "http://[fd12::1]/v1",
        "http://[::ffff:192.168.1.5]/v1",
        // No name of the internet ends like these either.
        "http://models.corp:11434/v1",
        "http://box.localdomain/v1",
        "http://box.test/v1",
    ] {
        let (_, _, side) = parsed(own).unwrap();
        assert_eq!(side, Side::OwnNetwork, "{own}");
    }
    for outside in [
        "http://api.example.org/v1",
        "http://localhost.example.org/v1",
        // Whoever holds a range of addresses answers for its names below `in-addr.arpa`.
        "http://4.3.2.1.in-addr.arpa:11434/v1",
        "http://93.184.216.34/v1",
        "http://100.128.0.1/v1",
        "http://[2001:db8::1]/v1",
        "http://[64:ff9b::5db8:d822]/v1",
        // A private address inside of another one is not the address that the system connects to.
        "http://[64:ff9b::192.168.1.5]/v1",
        "http://[2002:c0a8:105::1]/v1",
        "http://[::192.168.1.5]/v1",
    ] {
        assert_eq!(parsed(outside), Err(BadAddress::NeedsHttps), "{outside}");
    }
}

/// `169.254.169.254` in every form that a client would connect to.
#[test]
fn nobody_reaches_where_clouds_give_out_credentials() {
    for never in [
        "http://169.254.169.254/latest/meta-data",
        "https://169.254.169.254/",
        "http://2852039166/",
        "http://0xa9.0xfe.0xa9.0xfe/",
        "http://0251.0376.0251.0376/",
        "http://169.254.43518/",
        "http://[::ffff:169.254.169.254]/",
        "http://[::ffff:a9fe:a9fe]/",
        "http://[::a9fe:a9fe]/",
        "http://[64:ff9b::a9fe:a9fe]/",
        "http://[2002:a9fe:a9fe::1]/",
        "http://[fe80::1]/",
        "http://[fd00:ec2::254]/",
        "http://[fd20:ce::254]/",
        "https://[fd20:ce:0:0:0:0:0:254]:8443/v1",
        "http://100.100.100.200/",
        "http://168.63.129.16/",
        "http://192.0.0.192/",
        "http://[fd00:42::42]/",
        "http://[fd00:ec2::23]/",
        "http://[64:ff9b:1::a9fe:a9fe]/",
        "http://[2001:0:a9fe:a9fe::1]/",
        "http://0.0.0.0:8080/",
        "http://0/",
        "https://0.1.2.3/",
        "http://[::]/",
        "http://224.0.0.1/",
        "http://255.255.255.255/",
        "http://[ff02::1]/",
    ] {
        assert_eq!(parsed(never), Err(BadAddress::Forbidden), "{never}");
    }
}

#[test]
fn what_is_no_address_is_refused_without_being_repeated() {
    for (raw, why) in [
        ("", BadAddress::NotAnAddress),
        ("api.example.org/v1", BadAddress::NotAnAddress),
        ("ftp://api.example.org", BadAddress::NotAnAddress),
        ("file:///etc/passwd", BadAddress::NotAnAddress),
        ("unix:/run/docker.sock", BadAddress::NotAnAddress),
        ("https://", BadAddress::NotAnAddress),
        ("https://ana:hunter2@api.example.org", BadAddress::HasMore),
        (
            "https://api.example.org/v1?key=hunter2",
            BadAddress::HasMore,
        ),
        ("https://api.example.org/v1#hunter2", BadAddress::HasMore),
        ("http://ana:hunter2@api.example.org", BadAddress::HasMore),
        (
            "ftp://ana:hunter2@api.example.org",
            BadAddress::NotAnAddress,
        ),
    ] {
        assert_eq!(parsed(raw), Err(why), "{raw}");
        assert!(!why.to_string().contains("hunter2"));
    }
    let long = format!("https://api.example.org/{}", "x".repeat(LONGEST));
    assert_eq!(parsed(&long), Err(BadAddress::NotAnAddress));
}

#[test]
fn a_path_goes_below_the_address() {
    for (raw, below) in [
        ("https://api.example.org", "https://api.example.org/models"),
        (
            "https://api.example.org/v1/",
            "https://api.example.org/v1/models",
        ),
    ] {
        let address = Address::parse(raw).unwrap();
        assert_eq!(address.below("models").as_str(), below);
    }
}
