use proptest::prelude::*;

use super::*;

#[test]
fn what_is_only_written_in_another_way_is_the_same() {
    for (one, other) in [
        (r"5 \* 3 \[cm\]", "5 * 3 [cm]"),
        ("a &lt;b&gt; &amp; c", "a <b> & c"),
        // The line of a toggle.
        ("a &amp;lt; b", "a < b"),
        ("&#32;a&#x20;b&nbsp;", "a b"),
        ("a\t \u{a0}b", "a b"),
        ("a\r\nb", "a b"),
        ("a\\\nb", "a\nb"),
        ("a\n\n\nb", "a\r\n \r\nb"),
        ("“it’s”", "\"it's\""),
        ("a – b — c", "a - b - c"),
        ("so…", "so..."),
        ("so…", r"so\..."),
        ("soft\u{ad}ware", "software"),
        ("❤\u{fe0f}", "❤"),
        (r"C:\\Users", r"C:\Users"),
    ] {
        assert!(
            is_same(one, other),
            "{one:?} and {other:?}: {:?}",
            folded(one)
        );
    }
}

#[test]
fn what_says_something_else_is_not() {
    for (one, other) in [
        ("a", "A"),
        ("a b", "ab"),
        ("a\n\nb", "a b"),
        ("e", "é"),
        ("a*b", "a**b"),
        ("&copy;", "©"),
        ("&#12345678;", "&"),
        ("a&#0;b", "a\0b"),
        ("a&#x00;b", "a\0b"),
        ("a..", "a..."),
        ("", ""),
        (" ", ""),
    ] {
        assert!(!is_same(one, other), "{one:?} and {other:?}");
    }
}

#[test]
fn a_stretch_leads_back_to_all_that_it_was_made_of() {
    let text = "x\u{200b}\\*a\u{ad}&amp;&lt; \r\n b❤\u{fe0f}y";
    let folded = Folded::of(text);
    assert_eq!(folded.shown(), "x*a&< b❤y");
    let source = |words: &str| {
        let start = folded.shown().find(words).unwrap();
        &text[folded.source_of(&(start..start + words.len()))]
    };
    assert_eq!(source("x"), "x");
    assert_eq!(source("*a"), "\\*a");
    assert_eq!(source("&"), "&amp;");
    assert_eq!(source("<"), "&lt;");
    assert_eq!(source("< b"), "&lt; \r\n b");
    assert_eq!(source("❤"), "❤\u{fe0f}");
    assert_eq!(source("y"), "y");
}

#[test]
fn white_space_at_the_ends_of_words_is_told_from_them() {
    for (words, parts) in [
        ("a * b", ["", "a * b", ""]),
        ("\n  - b\r\n", ["\n  ", "- b", "\r\n"]),
        ("a\\\n", ["", "a", "\\\n"]),
        ("&#32;\u{ad} a&nbsp;", ["&#32;\u{ad} ", "a", "&nbsp;"]),
        (" \n", [" \n", "", ""]),
        ("", ["", "", ""]),
    ] {
        assert_eq!(split_ends(words), parts, "{words:?}");
    }
}

proptest! {
    /// The way back is right wherever it begins, also far down in a long text.
    #[test]
    fn the_source_of_a_stretch_says_what_the_stretch_says(
        parts in proptest::collection::vec("[ab \\\\*&;lt.“\u{ad}é\n\r]{0,8}", 1..60),
        repeat in 1..60_usize,
        start in 0..10_000_usize,
        len in 1..40_usize,
    ) {
        let text = parts.concat().repeat(repeat);
        let whole = Folded::of(&text);
        let places: Vec<usize> = whole.shown().char_indices().map(|(at, _)| at).collect();
        prop_assume!(!places.is_empty());
        let from = start % places.len();
        let end = places.get(from + len).copied().unwrap_or(whole.shown().len());
        let source = whole.source_of(&(places[from]..end));
        prop_assert_eq!(whole.shown_of(&source), places[from]..end);
        prop_assert_eq!(folded(&text[source]), &whole.shown()[places[from]..end]);
    }
}
