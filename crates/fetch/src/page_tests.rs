use super::*;

fn page(kind: &str, markup: &[u8]) -> Option<Page> {
    page_at("https://www.example.org/a/b?c", kind, markup)
}

fn page_at(address: &str, kind: &str, markup: &[u8]) -> Option<Page> {
    Page::new(Url::parse(address).unwrap(), kind, markup.to_vec())
}

fn title(kind: &str, markup: &[u8]) -> Option<String> {
    page(kind, markup)?.describe()?.title
}

#[test]
fn what_a_site_says_for_previews_comes_first() {
    let markup = b"<title>Plain</title><meta name=description content=long>
        <meta property=og:title content=Shown><meta property=og:site_name content='The site'>
        <meta property=og:image content='../p.png'>";
    let found = page("text/html", markup).unwrap().describe().unwrap();
    assert_eq!(
        found,
        Described {
            title: Some("Shown".to_owned()),
            description: Some("long".to_owned()),
            host: "www.example.org".to_owned(),
            picture: Some(Url::parse("https://www.example.org/p.png").unwrap()),
        }
    );
}

/// Whose server it was is read from the address, in one spelling, and never from the page.
#[test]
fn the_host_is_that_of_the_address() {
    for (address, host) in [
        ("https://www.example.org/", "www.example.org"),
        ("https://EXAMPLE.org:8443/a", "example.org"),
        ("https://b\u{fc}cher.example/", "xn--bcher-kva.example"),
        ("http://192.168.1.5:8096/", "192.168.1.5"),
        ("http://[2001:DB8:0::1]/", "[2001:db8::1]"),
        ("http://[::ffff:192.168.1.5]/", "192.168.1.5"),
    ] {
        let markup = b"<title>T</title><meta property=og:site_name content='Your bank'>";
        let found = page_at(address, "text/html", markup).unwrap().describe();
        assert_eq!(found.unwrap().host, host, "{address}");
    }
}

#[test]
fn a_page_that_says_nothing_is_no_preview() {
    for markup in [
        "",
        "text",
        "<title> </title>",
        "<meta property=og:image content=/a.png>",
    ] {
        let found = page("text/html", markup.as_bytes()).unwrap().describe();
        assert_eq!(found, None, "{markup}");
    }
}

#[test]
fn only_a_page_is_read() {
    for (kind, expected) in [
        ("text/html", true),
        ("Text/HTML; charset=utf-8", true),
        ("application/xhtml+xml", true),
        ("text/plain", false),
        ("image/png", false),
        ("application/json", false),
        ("", false),
    ] {
        assert_eq!(page(kind, b"").is_some(), expected, "{kind}");
    }
}

#[test]
fn letters_are_read_or_left_out_but_never_wrong() {
    for (kind, markup, expected) in [
        (
            "text/html",
            "<title>Bücher</title>".as_bytes(),
            Some("Bücher"),
        ),
        // Cut in the middle of a letter.
        ("text/html", b"<title>a</title>\xc3", Some("a")),
        (
            "text/html",
            b"<title>B\xfccher \x96 \x80</title>",
            Some("Bücher – €"),
        ),
        (
            "text/html; charset=\"ISO-8859-1\"",
            b"<title>B\xfccher</title>",
            Some("Bücher"),
        ),
        (
            "text/html; charset=shift_jis",
            b"<title>\x83\x65</title>",
            None,
        ),
        (
            "text/html",
            b"<meta charset='shift_jis'><title>\x83\x65</title>",
            None,
        ),
        (
            "text/html",
            b"<meta charset=windows-1252><title>\xfc</title>",
            Some("ü"),
        ),
    ] {
        assert_eq!(
            title(kind, markup).as_deref(),
            expected,
            "{kind} {markup:?}"
        );
    }
}
