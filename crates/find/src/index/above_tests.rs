//! What the pages above a page answer: weakly, what the page does not have itself.

use super::tests::{found, row};
use super::*;
use crate::constants::TITLES_FOUND;

/// Rows with a page above them: `(title, above)`, numbered from 0, all of the same age.
fn tree(rows: &[(&str, Option<u32>)]) -> TitleIndex {
    let mut index = TitleIndex::default();
    index.replace((0..).zip(rows).map(|(number, (title, above))| TitleRow {
        above: *above,
        ..row(number, title)
    }));
    index
}

#[test]
fn of_two_equal_pages_the_one_below_what_was_typed_comes_first() {
    // Two pages called the same, in different places. Without a word about the place the lower
    // number decides; with one, the page below it does.
    let index = tree(&[
        ("Kitchen", None),
        ("Website", None),
        ("Meeting notes", Some(0)),
        ("Meeting notes", Some(1)),
        ("Launch", Some(1)),
        ("Meeting notes", Some(4)),
    ]);
    assert_eq!(found(&index, "meeting"), [2, 3, 5]);
    assert_eq!(found(&index, "meeting notes"), [2, 3, 5]);
    // Both under "Website" have both words, however deep they are, and all others lack one.
    assert_eq!(found(&index, "website meeting")[..2], [3, 5]);
    assert_eq!(found(&index, "kitchen meeting")[0], 2);
}

#[test]
fn what_is_above_a_page_counts_less_than_what_is_in_its_title() {
    let mut index = tree(&[
        ("Website", None),
        ("Meeting notes", Some(0)),
        ("Meeting notes", None),
        ("Website meeting", None),
    ]);
    // A title that has both words is a better answer than a page below one of them, and the
    // page below "Website" has both all the same.
    assert_eq!(found(&index, "website meeting")[..2], [3, 1]);
    // And a page nobody is below is not found by a word of what is above another.
    assert_eq!(found(&index, "website"), [0, 3]);
    // However often the person opens the other page.
    index.personal([(2, Visits::new(9.0, Days::new(0.0)))], []);
    let listed = found(&index, "website meeting");
    let place = |number: u32| listed.iter().position(|listed| *listed == number);
    assert!(place(1) < place(2), "{listed:?}");
}

#[test]
fn pages_that_are_above_each_other_end_the_search_all_the_same() {
    let index = tree(&[
        ("Meeting notes", Some(1)),
        ("Meeting notes", Some(0)),
        ("Meeting notes", Some(9)),
    ]);
    assert_eq!(found(&index, "website meeting"), [0, 1, 2]);
}

#[test]
fn among_more_equal_pages_than_are_shown_those_below_what_was_typed_are_kept() {
    let mut rows = vec![("Website", None)];
    rows.extend((0..TITLES_FOUND * 2).map(|_| ("Meeting notes", None)));
    rows.push(("Meeting notes", Some(0)));
    let index = tree(&rows);
    let last = u32::try_from(rows.len() - 1).unwrap_or(u32::MAX);
    let listed = found(&index, "website meeting");
    assert_eq!(listed.len(), TITLES_FOUND);
    assert_eq!(
        listed.iter().position(|number| *number == last),
        Some(0),
        "{listed:?}"
    );
}
