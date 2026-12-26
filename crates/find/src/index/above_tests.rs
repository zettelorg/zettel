//! What the pages above a page decide: between equal pages, and nothing else.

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
    // After the page that is called so: both under "Website" before the one under "Kitchen",
    // however deep.
    assert_eq!(found(&index, "website meeting"), [1, 3, 5, 2]);
    assert_eq!(found(&index, "kitchen meeting"), [0, 2, 3, 5]);
}

#[test]
fn what_is_above_a_page_only_decides_between_equal_pages() {
    let mut index = tree(&[
        ("Website", None),
        ("Meeting notes", Some(0)),
        ("Meeting notes", None),
        ("Website meeting", None),
    ]);
    // A title that has both words is a better answer than a page below one of them, and the
    // page below "Website" comes before its equal that is somewhere else.
    assert_eq!(found(&index, "website meeting"), [3, 0, 1, 2]);
    // And a page nobody is below is not found by a word of what is above another.
    assert_eq!(found(&index, "website"), [0, 3]);
    // The person opens the other page often: that counts for more than its place.
    index.personal([(2, Visits::new(9.0, Days::new(0.0)))], []);
    let listed = found(&index, "website meeting");
    let place = |number: u32| listed.iter().position(|listed| *listed == number);
    assert!(place(2) < place(1), "{listed:?}");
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
        Some(1),
        "{listed:?}"
    );
}
