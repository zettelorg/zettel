//! Strings that a page writes one behind the other, with something between them that was there before.

use zettel_doc::engine::{DocEngine, OctoEngine, Stands};

use crate::crafted::{Bytes, HAS_LEFT, HAS_RIGHT, STRING};
use crate::documents::{client, loaded};
use crate::fixtures::Fixture;

const MOVER: u64 = 100;
const TYPIST: u64 = 200;

/// One case of the fixture `beside-marks`: its records.
struct Case(Vec<(String, Vec<u8>)>);

impl Case {
    fn all(&self, wanted: &str) -> Vec<Vec<u8>> {
        let named = self.0.iter().filter(|(name, _)| name == wanted);
        named.map(|(_, bytes)| bytes.clone()).collect()
    }

    /// The page after the block was moved and the text for it has come late.
    fn page(&self) -> OctoEngine {
        let log = ["page", "move", "late"].map(|name| self.all(name));
        loaded(None, &log.concat())
    }
}

/// The cases by their names, in their order.
fn cases() -> Vec<(String, Case)> {
    let mut cases: Vec<(String, Case)> = Vec::new();
    for (name, bytes) in Fixture::load("beside-marks").records() {
        if name == "case" {
            cases.push((String::from_utf8(bytes).unwrap(), Case(Vec::new())));
        } else {
            let (_, case) = cases.last_mut().unwrap();
            case.0.push((name, bytes));
        }
    }
    cases
}

fn strings(page: &OctoEngine, update: &[u8], by: u64) -> Vec<(String, Stands)> {
    let added = page.added_text(update, client(by));
    added
        .into_iter()
        .map(|part| (part.text, part.stands))
        .collect()
}

/// A page puts back "us right " in front of a bold word, of which "right " is bold: Yjs writes no mark,
/// because the word has it, and the second string has that mark of somebody else on its left. The same
/// behind a bold word, in front of a word with two marks, and where a word was typed and deleted since:
/// the strings read as one text on the page, and are one. Two strings around a letter are not, nor two
/// that are as far into two blocks.
#[test]
fn a_string_behind_what_is_no_letter_goes_on_where_the_one_before_it_ends() {
    let mut behind = Vec::new();
    for (name, case) in cases() {
        let expected = case.all("string").into_iter().map(|string| {
            let string = String::from_utf8(string).unwrap();
            match string.split_once(':') {
                Some(("behind", text)) => (text.to_owned(), Stands::Behind),
                Some(("apart", text)) => (text.to_owned(), Stands::Apart),
                Some(_) | None => panic!("{string}"),
            }
        });
        let expected: Vec<_> = expected.collect();
        let back = case.all("back").pop().unwrap();
        assert_eq!(strings(&case.page(), &back, TYPIST), expected, "{name}");
        if expected.iter().any(|(_, stands)| *stands == Stands::Behind) {
            behind.push(name);
        }
    }
    assert_eq!(
        behind,
        [
            "in front of a bold word",
            "behind a bold word at the end",
            "in front of a word with two marks",
            "where a word was deleted"
        ]
    );
}

/// Somebody new writes "us " and "right " and says what each has on its sides, byte by byte.
fn beside(right_of_first: (u64, u64), left_of_second: (u64, u64)) -> Vec<u8> {
    let (right, left) = (right_of_first, left_of_second);
    let update = Bytes::default().uints([1, 2, 300, 0]);
    let update = update.item(HAS_LEFT | HAS_RIGHT | STRING);
    let update = update.uints([MOVER, 6, right.0, right.1]).text("us ");
    let update = update.item(HAS_LEFT | STRING);
    update.uints([left.0, left.1]).text("right ").uint(0).0
}

/// What the document does not have is not known to be no letter, and neither is what is in a block
/// that is gone.
#[test]
fn only_what_the_document_shows_as_no_letter_is_not_in_between() {
    let (_, case) = cases().swap_remove(0);
    let page = case.page();
    let stand = |right, left| {
        let found = strings(&page, &beside(right, left), 300);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0], ("us ".to_owned(), Stands::Apart));
        assert_eq!(found[1].0, "right ");
        found[1].1
    };
    // The mark in front of the bold word, where the block is now.
    let mark = (MOVER, 7);
    assert_eq!(stand(mark, mark), Stands::Behind);
    // The first letter of that word, and its last.
    assert_eq!(stand((MOVER, 8), (MOVER, 8)), Stands::Apart);
    assert_eq!(stand(mark, (MOVER, 10)), Stands::Apart);
    // Clocks that nobody has heard of.
    assert_eq!(stand(mark, (MOVER, 999)), Stands::Apart);
    assert_eq!(stand((MOVER, 999), mark), Stands::Apart);
    assert_eq!(stand((999, 0), (999, 0)), Stands::Apart);
    // The same mark where the block was: that block is gone, and nothing is read in it.
    assert_eq!(stand((1, 7), (1, 7)), Stands::Apart);
}
