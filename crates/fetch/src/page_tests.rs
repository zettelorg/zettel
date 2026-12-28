use super::*;

fn page(kind: &str, markup: &[u8]) -> Option<Page> {
    let url = Url::parse("https://www.example.org/a/b?c").unwrap();
    Page::new(url, kind, markup.to_vec())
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
            site: Some("The site".to_owned()),
            host: "example.org".to_owned(),
            picture: Some(Url::parse("https://www.example.org/p.png").unwrap()),
        }
    );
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
