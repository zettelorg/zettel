use proptest::prelude::*;

use super::*;
use crate::markdown::{Names, parse};
use crate::words::Excerpt;

/// The page with other pieces in it, by what its Markdown is read as.
fn exchange(page: &str, pieces: &[Exchange]) -> Result<String, RewriteError> {
    let read = |markdown: &str| parse(markdown, &Names::default()).unwrap().blocks;
    let is_same_page = |markdown: &str| read(markdown) == read(page);
    super::exchange(page, pieces, is_same_page).map(|(markdown, _)| markdown)
}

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
    assert_eq!(changed("a * b", "a * x"), "  a * x  \n\n\nc &amp; d");
    assert_eq!(changed("c & d", "c"), "  a \\* b  \n\n\nc");
    // Two that are found in different ways do not get in each other's way.
    let both = [piece("c &amp;", "C &amp;"), piece("* b", "* B")];
    assert_eq!(exchange(page, &both).unwrap(), "  a * B  \n\n\nC &amp; d");
}

/// Few readings of the page are enough, however many pieces there are.
#[test]
fn the_first_claim_that_is_wrong_is_found() {
    let claims: Vec<Change<'_>> = (0..50)
        .map(|at| Change {
            place: at..at + 1,
            new: "",
            piece: at + 1,
            occurs: Occurs::Once,
        })
        .collect();
    for wrong in 0..claims.len() {
        let readings = std::cell::Cell::new(0);
        let found = first_wrong(&claims, |some| {
            readings.set(readings.get() + 1);
            some.len() <= wrong
        });
        assert_eq!(found.map(|claim| claim.piece), Some(wrong + 1));
        assert!(readings.get() <= 7, "{}", readings.get());
    }
    assert!(first_wrong(&claims, |_| true).is_none());
    assert!(first_wrong(&[], |_| false).is_none());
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

/// Memory is claimed by this, so it says what the exchange says, and refuses what that refuses.
#[test]
fn the_places_are_counted_before_anything_is_changed() {
    let everywhere = |old: &str, new: &str| Exchange {
        occurs: Occurs::Everywhere,
        ..piece(old, new)
    };
    // One that is only a part of an escaped character is no place, before the piece or behind it.
    for (page, after) in [
        ("a & c &amp; b", "a + c &amp; b"),
        ("a &amp; b, a & c", "a &amp; b, a + c"),
    ] {
        assert_eq!(exchange(page, &[piece("&", "+")]).unwrap(), after);
    }
    let page = "a &amp; b, a & c, a";
    let pieces = [everywhere("a", "x"), piece("c", "y"), everywhere("&", "+")];
    let counted = count(page, &pieces);
    let changed = super::exchange(page, &pieces, |_| true).map(|(_, done)| done);
    assert_eq!(counted, changed);
    let places: Vec<_> = counted.unwrap().iter().map(|it| it.places()).collect();
    assert_eq!(places, [3, 1, 1]);
    for wrong in [
        vec![piece("a", "x")],
        vec![piece("nowhere", "x")],
        vec![piece("a & c", "x"), everywhere("c", "y")],
        // Together they are more than a request may bring.
        vec![everywhere("a", &"x".repeat(4 << 20))],
    ] {
        let refused = count(page, &wrong).unwrap_err();
        let changed = super::exchange(page, &wrong, |_| true);
        assert_eq!(changed.unwrap_err(), refused);
    }
}

proptest! {
    /// Whatever is on a page and whatever is looked for: at most one stretch is replaced. It is written just like the
    /// piece, or the only one that is like it, and with the piece in its place the page is the same.
    #[test]
    fn nothing_changes_outside_of_the_place_that_was_found(
        page in "[ab \\\\*&;lt.“\"\n-]{0,40}",
        old in "[ab \\\\*&;lt.“\"\n-]{1,6}",
    ) {
        let changed = match exchange(&page, &[piece(&old, "X")]) {
            Ok(changed) => changed,
            // What is quoted is one place of the page.
            Err(RewriteError::Unlike { written: Written::Whole(written), .. }) => {
                prop_assert!(page.contains(&written));
                let ([before, _, after], [first, _, last]) = (split_ends(&old), split_ends(&written));
                prop_assert_eq!((before, after), (first, last), "{:?} for {:?}", written, old);
                let changed = exchange(&page, &[piece(&written, "X")]);
                prop_assert!(changed.is_ok(), "{:?}: {:?} for {:?}", page, written, old);
                return Ok(());
            }
            Err(_) => return Ok(()),
        };
        let (top, bottom) = changed.split_once('X').unwrap();
        prop_assert!(page.starts_with(top), "{:?} > {:?}", page, changed);
        prop_assert!(page.ends_with(bottom), "{:?} > {:?}", page, changed);
        prop_assert!(top.len() + bottom.len() < page.len());
        let place = top.len()..page.len() - bottom.len();
        prop_assert!(Signs::of(&page).are_whole_in(&place), "{:?} > {:?}", page, changed);
        let gone = &page[place];
        if gone != old {
            // White space at the ends is what was named, and no more.
            let ([before, _, after], [first, words, last]) = (split_ends(&old), split_ends(gone));
            prop_assert_eq!((before, after), (first, last), "{:?} for {:?}", gone, old);
            let alike = Searched::new(&page).places(words, Likeness::Lenient);
            prop_assert!(matches!(alike, Places::One(_)), "{:?} for {:?}", gone, old);
            let read = |markdown: &str| parse(markdown, &Names::default()).unwrap().blocks;
            prop_assert_eq!(read(&format!("{top}{old}{bottom}")), read(&page));
        }
    }
}
