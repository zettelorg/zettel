//! Where a string stands behind the one before it, by what an update says about the two.

use std::cell::RefCell;

use super::{Between, MOST_LOOKS, Page, Stands, added_text};
use crate::engine::client::ClientId;
use crate::engine::clocks::Clocks;
use crate::engine::looks::{Look, Pays};
use crate::engine::update::{Holds, Id, Place, Section, Step, UpdateScan};

const ANA: u64 = 7;
const BOB: u64 = 8;

/// A page that says the same of whatever it is asked, and keeps what that was.
struct Asked {
    says: Between,
    about: RefCell<Vec<(Id, Id)>>,
}

impl Asked {
    fn saying(says: Between) -> Self {
        let about = RefCell::default();
        Self { says, about }
    }
}

impl Page for Asked {
    fn shows(&self, first: Id, last: Id, _: Look) -> Between {
        self.about.borrow_mut().push((first, last));
        self.says
    }
}

/// Somebody who pays for so many looks, and counts how often they were asked to.
struct Payer {
    has: usize,
    asked: usize,
}

impl Payer {
    fn with(has: usize) -> Self {
        Self { has, asked: 0 }
    }
}

impl Pays for Payer {
    fn look(&mut self) -> Option<()> {
        self.asked += 1;
        self.has = self.has.checked_sub(1)?;
        Some(())
    }
}

fn id(client: u64, clock: u64) -> Option<Id> {
    Some(Id { client, clock })
}

fn text(letters: &'static str, left: Option<Id>, right: Option<Id>) -> Step<'static> {
    Step {
        len: letters.encode_utf16().count() as u64,
        place: Place::Beside { left, right },
        holds: Holds::Text(letters),
    }
}

fn mark(left: Option<Id>) -> Step<'static> {
    Step {
        len: 1,
        place: Place::Beside { left, right: None },
        holds: Holds::Mark,
    }
}

/// Ana's structs from this clock on.
fn from(start: u64, steps: Vec<Step<'static>>) -> Section<'static> {
    Section {
        client: ANA,
        start,
        steps,
    }
}

/// How the strings of Ana stand, of whom the document has everything before the clock `known`.
fn stands(known: u64, sections: Vec<Section<'static>>, page: &Asked) -> Vec<(String, Stands)> {
    stands_for(known, sections, page, &mut Payer::with(usize::MAX))
}

/// The same, when this one pays for the looks.
fn stands_for(
    known: u64,
    sections: Vec<Section<'static>>,
    page: &Asked,
    payer: &mut Payer,
) -> Vec<(String, Stands)> {
    let mut clocks = Clocks::default();
    clocks.raise(ANA, known);
    let structs = sections.iter().map(|section| section.steps.len()).sum();
    let update = UpdateScan {
        sections,
        deleted: Vec::new(),
        structs,
    };
    let added = added_text(&update, &clocks, ClientId::new(ANA).unwrap(), page, payer);
    added
        .into_iter()
        .map(|part| (part.text, part.stands))
        .collect()
}

fn nothing_shown() -> Asked {
    Asked::saying(Between::Something)
}

const APART: Stands = Stands::Apart;
const BEHIND: Stands = Stands::Behind;

fn are(strings: &[(&str, Stands)]) -> Vec<(String, Stands)> {
    let strings = strings.iter();
    strings
        .map(|(text, stands)| ((*text).to_owned(), *stands))
        .collect()
}

#[test]
fn a_string_is_behind_the_last_letter_of_the_one_before_it() {
    let page = nothing_shown();
    let steps = vec![text("ab", None, None), text("cd", id(ANA, 11), None)];
    assert_eq!(
        stands(10, vec![from(10, steps)], &page),
        are(&[("ab", APART), ("cd", BEHIND)])
    );
    // Somebody else's letter has the same clock, and is another letter.
    let steps = vec![text("ab", None, None), text("cd", id(BOB, 11), None)];
    assert_eq!(
        stands(10, vec![from(10, steps)], &page),
        are(&[("ab", APART), ("cd", APART)])
    );
    // Not the last letter.
    let steps = vec![text("ab", None, None), text("cd", id(ANA, 10), None)];
    assert_eq!(
        stands(10, vec![from(10, steps)], &page),
        are(&[("ab", APART), ("cd", APART)])
    );
    assert_eq!(
        page.about.borrow().len(),
        0,
        "the strings have nothing on their right"
    );
}

#[test]
fn marks_of_the_update_behind_a_string_are_not_in_between() {
    let page = nothing_shown();
    let behind_marks = |left| {
        let marks = [mark(id(ANA, 11)), mark(id(ANA, 12))];
        let mut steps = vec![text("ab", None, None)];
        steps.extend(marks);
        steps.push(text("cd", left, None));
        stands(10, vec![from(10, steps)], &page)
    };
    assert_eq!(
        behind_marks(id(ANA, 12)),
        are(&[("ab", APART), ("cd", BEHIND)])
    );
    assert_eq!(
        behind_marks(id(ANA, 13)),
        are(&[("ab", APART), ("cd", BEHIND)])
    );
    // A mark of somebody else has the same clock.
    assert_eq!(
        behind_marks(id(BOB, 13)),
        are(&[("ab", APART), ("cd", APART)])
    );
}

/// The marks are behind the string that was written last. The one after that has them no more.
#[test]
fn the_marks_behind_a_string_are_not_behind_the_next_one() {
    let page = nothing_shown();
    let steps = vec![
        text("ab", None, None),
        mark(id(ANA, 11)),
        text("cd", id(ANA, 12), None),
        text("ef", id(ANA, 12), None),
    ];
    assert_eq!(
        stands(10, vec![from(10, steps)], &page),
        are(&[("ab", APART), ("cd", BEHIND), ("ef", APART)])
    );
}

#[test]
fn a_mark_elsewhere_is_not_behind_the_letters() {
    let page = nothing_shown();
    let steps = vec![
        text("ab", None, None),
        mark(id(BOB, 3)),
        text("cd", id(ANA, 12), None),
    ];
    assert_eq!(
        stands(10, vec![from(10, steps)], &page),
        are(&[("ab", APART), ("cd", APART)])
    );
}

/// The document has the first letters of a string. What the update says about its sides was so when
/// those were written, and the rest of it is behind nothing.
#[test]
fn a_string_that_the_document_has_in_part_is_behind_nothing() {
    let page = Asked::saying(Between::NoLetter);
    let new = || from(20, vec![text("ab", None, id(BOB, 5))]);
    let known_in_part = |left| from(8, vec![text("cdef", left, None)]);
    for left in [id(ANA, 21), id(BOB, 5)] {
        assert_eq!(
            stands(10, vec![new(), known_in_part(left)], &page),
            are(&[("ab", APART), ("ef", APART)])
        );
    }
    assert_eq!(page.about.borrow().len(), 0);
    // And nothing is behind it by what it has on its right.
    let steps = vec![text("cdef", None, id(BOB, 5)), text("gh", id(BOB, 5), None)];
    assert_eq!(
        stands(10, vec![from(8, steps)], &page),
        are(&[("ef", APART), ("gh", APART)])
    );
    assert_eq!(page.about.borrow().len(), 0);
}

/// The string before has something on its right that was there, and this one has something on its left
/// that was there: the document is asked what it shows from the one to the other.
#[test]
fn what_was_there_between_two_strings_is_asked_of_the_document() {
    let steps = || {
        vec![
            text("ab", None, id(BOB, 5)),
            text("cd", id(BOB, 9), id(BOB, 30)),
            text("ef", id(ANA, 13), id(BOB, 40)),
            text("gh", id(ANA, 3), None),
            text("ij", id(BOB, 44), None),
        ]
    };
    let page = Asked::saying(Between::NoLetter);
    assert_eq!(
        stands(10, vec![from(10, steps())], &page),
        are(&[
            ("ab", APART),
            ("cd", BEHIND),
            ("ef", BEHIND),
            ("gh", BEHIND),
            ("ij", APART)
        ])
    );
    let (bob, ana) = (
        |clock| Id { client: BOB, clock },
        |clock| Id { client: ANA, clock },
    );
    // Of what the string before it has on its right, each time, to what this one has on its left: her
    // own from before is like anybody's. The last has nothing on its right to ask about.
    assert_eq!(*page.about.borrow(), [(bob(5), bob(9)), (bob(40), ana(3))]);

    let page = nothing_shown();
    assert_eq!(
        stands(10, vec![from(10, steps())], &page),
        are(&[
            ("ab", APART),
            ("cd", APART),
            ("ef", BEHIND),
            ("gh", APART),
            ("ij", APART)
        ])
    );
}

/// A mark of the update can be behind what was there, and a string behind that mark.
#[test]
fn a_mark_of_the_update_behind_what_was_there_is_not_in_between() {
    let steps = || {
        vec![
            text("ab", None, id(BOB, 5)),
            mark(id(BOB, 5)),
            text("cd", id(ANA, 12), None),
        ]
    };
    let page = Asked::saying(Between::NoLetter);
    assert_eq!(
        stands(10, vec![from(10, steps())], &page),
        are(&[("ab", APART), ("cd", BEHIND)])
    );
    assert_eq!(page.about.borrow().len(), 1);
    assert_eq!(
        stands(10, vec![from(10, steps())], &nothing_shown()),
        are(&[("ab", APART), ("cd", APART)])
    );
}

/// Each look reads a text up to a place. An update gets so many of them, and what it writes behind
/// more places begins a text of its own.
#[test]
fn the_document_is_asked_a_few_times_for_an_update() {
    let page = Asked::saying(Between::NoLetter);
    let many = MOST_LOOKS as u64 + 2;
    let strings = (0..many).map(|at| {
        let left = at.checked_sub(1).and_then(|before| id(BOB, before));
        text("a", left, id(BOB, at))
    });
    let found = stands(10, vec![from(10, strings.collect())], &page);
    let behind = |stands: Stands| found.iter().filter(|(_, found)| *found == stands).count();
    assert_eq!((behind(BEHIND), behind(APART)), (MOST_LOOKS, 2));
    assert_eq!(found.first().map(|(_, stands)| *stands), Some(APART));
    assert_eq!(found.last().map(|(_, stands)| *stands), Some(APART));
    assert_eq!(page.about.borrow().len(), MOST_LOOKS);
}

/// So many strings, each behind something that was there and in front of something that was there.
fn strings_at_places(many: u64) -> Vec<Section<'static>> {
    let strings = (0..many).map(|at| {
        let left = at.checked_sub(1).and_then(|before| id(BOB, before));
        text("a", left, id(BOB, at))
    });
    vec![from(10, strings.collect())]
}

/// A look reads as much as the page is long. Whoever pays is asked before each one, and the document
/// is asked nothing that was not paid for: those strings begin texts of their own.
#[test]
fn the_document_is_asked_only_what_is_paid_for() {
    let page = Asked::saying(Between::NoLetter);
    let mut payer = Payer::with(3);
    let found = stands_for(10, strings_at_places(10), &page, &mut payer);
    let stands: Vec<_> = found.iter().map(|(_, stands)| *stands).collect();
    let mut expected = vec![APART, BEHIND, BEHIND, BEHIND];
    expected.resize(10, APART);
    assert_eq!(stands, expected);
    assert_eq!(page.about.borrow().len(), 3);
    // The first string is behind nothing, and each of the others asks.
    assert_eq!(payer.asked, 9);

    let page = Asked::saying(Between::NoLetter);
    let mut payer = Payer::with(0);
    let found = stands_for(10, strings_at_places(10), &page, &mut payer);
    assert!(found.iter().all(|(_, stands)| *stands == APART));
    assert_eq!(page.about.borrow().len(), 0);
}

/// Nobody pays for a look that is not taken: not for one more than an update gets, and not where the
/// update says itself what is between two strings.
#[test]
fn only_a_look_at_the_document_is_paid_for() {
    let page = Asked::saying(Between::NoLetter);
    let mut payer = Payer::with(usize::MAX);
    stands_for(
        10,
        strings_at_places(MOST_LOOKS as u64 + 9),
        &page,
        &mut payer,
    );
    assert_eq!(payer.asked, MOST_LOOKS);
    assert_eq!(page.about.borrow().len(), MOST_LOOKS);

    let mut payer = Payer::with(usize::MAX);
    let steps = vec![
        text("ab", None, id(BOB, 5)),
        mark(id(ANA, 11)),
        text("cd", id(ANA, 12), None),
        // The string before it has nothing on its right.
        text("ef", id(BOB, 7), None),
    ];
    let found = stands_for(10, vec![from(10, steps)], &page, &mut payer);
    assert_eq!(found, are(&[("ab", APART), ("cd", BEHIND), ("ef", APART)]));
    assert_eq!(payer.asked, 0);
}
