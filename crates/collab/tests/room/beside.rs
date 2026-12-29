//! A text that a page puts back where the text beside it has a mark already: what real Yjs wrote, through
//! the room. `crates/doc/tests/engine_fixtures/beside-marks.mjs` records it.

use std::ops::Range;

use zettel_doc::engine::lib0::Reader;

use crate::support::rig::Rig;
use crate::unseen::{SECOND, texts};

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../doc/tests/engine_fixtures/beside-marks.bin"
);

/// One case of the fixture: its name and its records.
struct Case {
    name: String,
    records: Vec<(String, Vec<u8>)>,
}

impl Case {
    fn all(&self, wanted: &str) -> Vec<Vec<u8>> {
        let named = self.records.iter().filter(|(name, _)| name == wanted);
        named.map(|(_, bytes)| bytes.clone()).collect()
    }

    fn text(&self, wanted: &str) -> String {
        String::from_utf8(self.all(wanted).pop().unwrap()).unwrap()
    }

    /// The clocks that the page names: the letters of what it puts back, as they were.
    fn clocks(&self) -> Vec<Range<u64>> {
        let range = |range: Vec<u8>| {
            let range = String::from_utf8(range).unwrap();
            let (first, len) = range.split_once(':').unwrap();
            let first: u64 = first.parse().unwrap();
            first..first + len.parse::<u64>().unwrap()
        };
        self.all("clocks").into_iter().map(range).collect()
    }
}

fn cases() -> Vec<Case> {
    let bytes = std::fs::read(FIXTURE).unwrap();
    let mut reader = Reader::new(&bytes);
    let mut cases: Vec<Case> = Vec::new();
    while !reader.is_empty() {
        let name = reader.string().unwrap().to_owned();
        let bytes = reader.buffer().unwrap().to_vec();
        if name == "case" {
            let name = String::from_utf8(bytes).unwrap();
            let records = Vec::new();
            cases.push(Case { name, records });
        } else {
            cases.last_mut().unwrap().records.push((name, bytes));
        }
    }
    cases
}

/// What the room has of a case in the end.
struct Played {
    /// What it still waited for after the page had put its text back.
    waited: Vec<String>,
    /// The page then, and ten seconds later.
    at_once: Vec<String>,
    later: Vec<String>,
}

/// Somebody moves the first block while another types in it. The text comes late, for a block that is
/// gone, and the room waits for the page of its author to put it back, which that page does.
fn play(case: &Case) -> Played {
    let mut rig = Rig::new();
    let author = rig.join(1, 1);
    for update in case.all("page") {
        rig.send(&author, update);
    }
    rig.save_all();
    let mover = rig.join(100, 2);
    let typist = rig.join(200, 3);
    for update in case.all("move") {
        rig.send(&mover, update);
    }
    rig.send(&typist, case.all("late").pop().unwrap());
    rig.save_all();
    let waits = |rig: &Rig| -> Vec<String> {
        let notes = rig.db.notes.values();
        notes.map(|note| note.text.text.clone()).collect()
    };
    assert_eq!(waits(&rig), [case.text("typed")], "{}", case.name);

    rig.rescue(&typist, case.clocks());
    rig.send(&typist, case.all("back").pop().unwrap());
    rig.save_all();
    let (waited, at_once) = (waits(&rig), texts(&rig));
    rig.wait(11 * SECOND);
    rig.save_all();
    assert!(rig.closed.is_empty(), "{}", case.name);
    Played {
        waited,
        at_once,
        later: texts(&rig),
    }
}

/// "us right " is put back in front of a bold word, and "right " is bold: Yjs writes no mark for it,
/// because the word has one, and the second string has that mark on its left, which somebody else
/// wrote. The page names both strings as one text, and they are one: the room finds it, and does not put
/// it there once more. The same behind a bold word, in front of a word with two marks, and where
/// somebody has typed a word and deleted it since.
#[test]
fn a_text_that_is_put_back_beside_a_mark_is_on_the_page_once() {
    let cases = cases();
    let beside: Vec<&Case> = cases.iter().take(4).collect();
    let names: Vec<&str> = beside.iter().map(|case| case.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "in front of a bold word",
            "behind a bold word at the end",
            "in front of a word with two marks",
            "where a word was deleted"
        ]
    );
    for case in beside {
        let played = play(case);
        let name = &case.name;
        assert_eq!(played.waited, [""; 0], "{name}");
        let page = [
            "Dial two".to_owned(),
            case.text("reads"),
            "three".to_owned(),
        ];
        assert_eq!(played.at_once, page, "{name}");
        assert_eq!(played.later, page, "{name}");
    }
}

/// Two strings around a letter, or in two blocks, are no text that reads as the page named it. The room
/// goes on waiting, and then puts it back itself: it is there twice, and no letter is lost.
#[test]
fn strings_with_a_letter_between_them_are_not_one_text() {
    let cases = cases();
    let apart: Vec<&Case> = cases.iter().skip(4).collect();
    let names: Vec<&str> = apart.iter().map(|case| case.name.as_str()).collect();
    assert_eq!(names, ["around a letter", "in two blocks"]);
    for case in apart {
        let played = play(case);
        let (name, typed) = (&case.name, case.text("typed"));
        assert_eq!(played.waited, std::slice::from_ref(&typed), "{name}");
        let letters = |page: &[String]| page.concat().chars().count();
        let twice = letters(&played.at_once) + typed.chars().count();
        assert_eq!(letters(&played.later), twice, "{name}: {:?}", played.later);
    }
}
