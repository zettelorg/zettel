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
