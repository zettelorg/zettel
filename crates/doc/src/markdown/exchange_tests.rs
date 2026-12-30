use proptest::prelude::*;

use super::*;
use crate::words::Excerpt;

fn piece(old: &str, new: &str) -> Exchange {
    Exchange {
        old: old.to_owned(),
        new: new.to_owned(),
        occurs: Occurs::Once,
    }
}

fn why(page: &str, old: &str) -> NotOne {
    let error = exchange(page, &[piece(old, "x")]).unwrap_err();
    let RewriteError::NotOne { piece: 1, why } = error else {
        panic!("{error:?}");
    };
    why
}

#[test]
fn only_the_stretch_that_was_found_is_another() {
    let page = "  a \\* b  \n\n\nc &amp; d";
    let changed = |old: &str, new: &str| exchange(page, &[piece(old, new)]).unwrap();
    assert_eq!(changed("a * b", "a * x"), "  a \\* x  \n\n\nc &amp; d");
    assert_eq!(changed("c & d", "c"), "  a \\* b  \n\n\nc");
    // Two that are found in different ways do not get in each other's way.
    let both = [piece("c &amp;", "C &amp;"), piece("* b", "* B")];
    assert_eq!(exchange(page, &both).unwrap(), "  a \\* B  \n\n\nC &amp; d");
}

#[test]
fn a_very_long_piece_has_to_be_as_the_page_has_it() {
    let page = "a \\* b and c";
    let long = "word ".repeat(MAX_LENIENT / 5 + 1);
    let error = exchange(page, &[piece("a * b", &long)]).unwrap_err();
    assert!(matches!(error, RewriteError::NotOne { piece: 1, .. }));
    let changed = exchange(page, &[piece("a \\* b", &long)]).unwrap();
    assert_eq!(changed, format!("{long} and c"));
}

#[test]
fn whoever_names_what_is_not_there_is_shown_what_is() {
    let page = "# Plan\n\nWe leave on Monday at nine.\n\nBread\n";
    let NotOne::Nowhere { closest } = why(page, "We leave on Tuesday at nine.") else {
        panic!("it is not there");
    };
    let closest: Vec<_> = closest.iter().map(Excerpt::as_str).collect();
    assert_eq!(closest, ["We leave on Monday at nine."]);
    assert_eq!(why(page, ""), NotOne::Empty);
}

proptest! {
    /// Whatever is on a page and whatever is looked for: at most one stretch is replaced, and it is one that is
    /// like the piece.
    #[test]
    fn nothing_changes_outside_of_the_place_that_was_found(
        page in "[ab \\\\*&;lt.“\"\n-]{0,40}",
        old in "[ab \\\\*&;lt.“\"\n-]{1,6}",
    ) {
        let Ok(changed) = exchange(&page, &[piece(&old, "X")]) else {
            return Ok(());
        };
        let (top, bottom) = changed.split_once('X').unwrap();
        prop_assert!(page.starts_with(top), "{:?} > {:?}", page, changed);
        prop_assert!(page.ends_with(bottom), "{:?} > {:?}", page, changed);
        prop_assert!(top.len() + bottom.len() < page.len());
        let gone = &page[top.len()..page.len() - bottom.len()];
        let is_like = Searched::new(gone).places(old.trim(), Likeness::Lenient);
        prop_assert!(gone == old || matches!(is_like, Places::One(_)), "{:?} for {:?}", gone, old);
    }
}
