use std::time::{Duration, Instant};

use super::*;

fn title(markup: &str) -> Option<String> {
    Head::read(markup).title
}

#[test]
fn the_tags_of_a_head_are_found_wherever_they_are() {
    let head = Head::read(
        "<!DOCTYPE html><html><head><!-- <title>No</title> --><script>var a = '<title>No</title>';</script>
         <STYLE>a::after { content: '<title>' }</STYLE>
         <TITLE lang=en>Salt &amp; pepper &#x2014; a &quot;story&quot;</TITLE>
         <meta property='og:title' content=\"A > B &lt;b&gt;\">
         <meta content='Second first' name=Description><meta name=description content=Later>
         <meta property=og:image content=/a.png/><meta name=\"twitter:title\"><meta charset=utf-8>",
    );
    assert_eq!(head.title.as_deref(), Some("Salt & pepper — a \"story\""));
    assert_eq!(head.meta(&["og:title"]), Some("A > B <b>"));
    assert_eq!(head.meta(&["description"]), Some("Second first"));
    assert_eq!(head.meta(&["nothing", "og:image"]), Some("/a.png/"));
    assert_eq!(head.meta(&["twitter:title"]), None);
}

#[test]
fn an_empty_one_leaves_its_place_to_the_next() {
    let head = Head::read("<meta name=description content=' '><meta name=description content=x>");
    assert_eq!(head.meta(&["description"]), Some("x"));
}

#[test]
fn markup_that_is_cut_off_ends_the_search() {
    for cut in [
        "<",
        "<title",
        "<title>never ends",
        "<title>a</titl",
        "<!-- <title>a</title>",
        "<script><title>a</title>",
        "<a href=\"<title>a</title>",
        "<!",
        "</",
    ] {
        assert_eq!(title(cut), None, "{cut}");
    }
    assert_eq!(title("<> <1> </> <title>a</title>").as_deref(), Some("a"));
    assert_eq!(title("<title>é</title").as_deref(), Some("é"));
}

#[test]
fn pieces_are_small() {
    let long = "é".repeat(PIECE_BYTES);
    let found = title(&format!("<title>{long}</title>")).unwrap();
    assert_eq!(found.len(), PIECE_BYTES);
    let huge = format!("<meta name=description content='{long}'><title>a</title>");
    let head = Head::read(&huge);
    assert_eq!(
        (head.meta(&["description"]), head.title.as_deref()),
        (None, Some("a"))
    );
}

/// Each of these takes a time that grows with the square of its length for a reader that goes back.
#[test]
fn no_markup_takes_long() {
    let size = 2 << 20;
    let attributes: String = (0..700).map(|number| format!("a{number} ")).collect();
    let attributes = format!("<meta {attributes}>");
    assert!(attributes.len() <= PIECE_BYTES);
    for piece in [
        "<",
        "<!--",
        "<title>",
        "<script>",
        "</",
        "<a b=\"",
        "<a ",
        "<meta ",
        "&",
        "<title></title>",
        &attributes,
    ] {
        let markup = piece.repeat(size / piece.len());
        let began = Instant::now();
        let _ = Head::read(&markup);
        let took = began.elapsed();
        assert!(took < Duration::from_secs(5), "{piece:.20} took {took:?}");
    }
}

#[test]
fn the_end_of_a_head_is_seen_in_any_pieces() {
    for (page, expected) in [
        ("<head></head>", true),
        ("<head></HEAD >", true),
        ("<head><header></header>", false),
        ("<head></head", false),
        ("", false),
    ] {
        for first in 0..=page.len() {
            let bytes = page.as_bytes();
            let found = ends_here(&bytes[..first], first) || ends_here(bytes, page.len() - first);
            assert_eq!(found, expected, "{page} cut at {first}");
        }
    }
}
