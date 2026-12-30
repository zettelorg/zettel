use super::*;

fn around(text: &str, words: &str) -> String {
    let start = text.find(words).unwrap();
    let excerpt = Excerpt::around(text, &(start..start + words.len()));
    excerpt.as_str().to_owned()
}

fn like(text: &str, words: &str) -> Vec<String> {
    let closest = closest(text, words).into_iter();
    closest.map(|excerpt| excerpt.to_string()).collect()
}

#[test]
fn an_excerpt_is_the_line_or_what_is_near_in_a_long_one() {
    assert_eq!(around("one\ntwo three\nfour", "two"), "two three");
    assert_eq!(around("one\0two\0three", "two"), "two");
    let long = format!("{}here{}", "é".repeat(100), "ü".repeat(100));
    let near = format!("…{}here{}…", "é".repeat(40), "ü".repeat(40));
    assert_eq!(around(&long, "here"), near);
    let cut = format!("{}…", "x".repeat(Excerpt::MAX_CHARS));
    assert_eq!(around(&"x".repeat(1_000), &"x".repeat(500)), cut);
    assert_eq!(Excerpt::of_line("a line").as_str(), "a line");
}

#[test]
fn the_lines_that_are_most_like_the_words_are_shown() {
    let page = "# Trip\n\nWe leave on Monday at nine.\n\nWe come back on Friday.\n\nBread, milk\n";
    let found = like(page, "We leave on monday, at ten.");
    assert_eq!(found[0], "We leave on Monday at nine.");
    assert!(!found.contains(&"Bread, milk".to_owned()));
    // A letter that is wrong.
    assert_eq!(like(page, "Bread, mlik"), ["Bread, milk"]);
    // Nothing like it, too few letters to say, and an empty page.
    assert!(like(page, "xyzzy").is_empty());
    assert!(like(page, "We").is_empty());
    assert!(like("", "We leave").is_empty());
    // Of many that are the same only the first few are shown.
    assert_eq!(like(&"same line\n".repeat(20), "some line").len(), SHOWN);
}

/// All of a page can be one paragraph.
#[test]
fn in_a_long_line_the_part_that_is_like_the_words_is_shown() {
    let filler = "lorem ipsum ".repeat(200);
    let page = format!("{filler}the train leaves at nine {filler}");
    let found = like(&page, "the train leaves at ten");
    assert_eq!(found.len(), 1);
    assert!(found[0].contains("the train leaves at nine"), "{found:?}");
    assert!(found[0].chars().count() <= Excerpt::MAX_CHARS + 2 * AROUND + 2);
}

#[test]
fn a_stretch_is_quoted_whole_unless_it_is_very_long() {
    let short = "é".repeat(Written::MAX_CHARS);
    assert_eq!(Written::of(&short), Written::Whole(short.clone()));
    let Written::Beginning(excerpt) = Written::of(&format!("{short}x")) else {
        panic!("it is too long");
    };
    assert_eq!(excerpt.as_str().chars().count(), Excerpt::MAX_CHARS + 1);
    let shown = Written::of(" a\n").to_string();
    assert!(shown.ends_with("\n<<<\n a\n\n>>>"), "{shown}");
}

/// Whoever copies them would send a plain space or nothing, and be told the same again.
#[test]
fn characters_that_nobody_sees_are_named_beside_the_quote() {
    let shown = Written::of("5\u{a0}km – or\u{ad} more\n").to_string();
    assert!(
        shown.contains("\n<<<\n5\u{a0}km – or\u{ad} more\n\n>>>\n"),
        "{shown}"
    );
    assert!(
        shown.ends_with("\n5[U+00A0]km – or[U+00AD] more\n"),
        "{shown}"
    );
}
