//! The mark of a comment thread, which the server puts on words for whoever commented.

use zettel_api::ThreadId;
use zettel_collab::{
    EditName, EditRefused, EditTicket, Input, Output, Plan, Policy, QuoteRefused, Receipt,
    ReloadReason, SaveResult,
};
use zettel_doc::blocks::comment_mark;
use zettel_doc::engine::{DocEngine, EditRefusal, MarkName, Node, TextRange};
use zettel_doc::markdown::Names;
use zettel_doc::words::{NotOne, QuoteError};

use crate::support::account;
use crate::support::db::Db;
use crate::support::fragile::{CRACK, Fragile};
use crate::support::rig::{Rig, logs};

/// The plan that marks all the text of the page for a new thread, as the request named `key` of account 7.
fn marking(key: u8) -> (Plan, ThreadId) {
    let thread = ThreadId::generate();
    let receipt = Receipt {
        turn: Some(Box::new(()) as Box<_>),
        name: Some(EditName {
            key: [key; 32],
            account: account(7),
            request: [2; 32],
        }),
        ..Receipt::default()
    };
    let plan = Plan::mark(thread, TextRange::everything(), Vec::new, receipt, drop);
    (plan, thread)
}

fn ask(rig: &mut Rig, ticket: u64, plan: Plan) {
    let (author, ticket) = (account(7), EditTicket(ticket));
    rig.input(Input::Edit {
        plan,
        author,
        ticket,
    });
}

fn answers(rig: &mut Rig) -> Vec<(u64, Result<zettel_api::BodyPoint, EditRefused>)> {
    let mut answers = Vec::new();
    for said in std::mem::take(&mut rig.said) {
        if let Output::Answer { ticket, result } = said {
            answers.push((ticket.0, result));
        }
    }
    answers
}

/// The names of the marks on each run of text, block by block.
fn marks(rig: &Rig) -> Vec<Vec<MarkName>> {
    let tree = rig.db.document().tree().unwrap();
    let mut found = Vec::new();
    for block in &tree.children {
        let Node::Element(block) = block else {
            panic!("no block");
        };
        for child in &block.children {
            let Node::Text(runs) = child else { continue };
            found.extend(runs.iter().map(|run| run.marks.keys().cloned().collect()));
        }
    }
    found
}

/// **A thread is marked exactly if the rows of its mark are stored.** What says so goes with those rows into the
/// one batch that stores them, with the entry that the mark is, and is in no other batch before or after.
#[test]
fn the_mark_of_a_thread_is_told_with_the_rows_that_are_the_mark() {
    let mut rig = Rig::new();
    let mut ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "words");
    rig.send(&ana, update);
    let update = ana.editor.add_block(1, "b", "more");
    rig.send(&ana, update);
    rig.save_all();
    let _ = rig.read(&mut ana);

    let (plan, thread) = marking(1);
    ask(&mut rig, 1, plan);
    assert_eq!(answers(&mut rig), [], "answered after the commit");
    let out = rig.freeze();
    let told: Vec<_> = out.marks().collect();
    let last = out.rows().last().unwrap().seq;
    assert_eq!(told.len(), 1);
    assert_eq!((told[0].0.thread(), told[0].1), (thread, last));
    // It comes back unsaved, and says the same the next time. Nothing was stored in between.
    rig.input(Input::Saved(out.ended(SaveResult::Unclear)));
    drop(out);
    assert_eq!(marks(&rig), [vec![], vec![]]);
    let out = rig.freeze();
    assert_eq!(out.marks().count(), 1);
    let saved = rig.db.save(&out, rig.db.epoch);
    rig.input(Input::Saved(out.ended(saved)));
    drop(out);
    assert_eq!(answers(&mut rig), [(1, Ok(rig.db.point(rig.db.last())))]);

    // The words have the mark and are the words that they were, and nobody is their author for it.
    let name = comment_mark(thread).name;
    assert_eq!(marks(&rig), [vec![name.clone()], vec![name]]);
    assert_eq!(rig.text(), ["words", "more"]);
    let (_, row) = rig.db.history().last().unwrap();
    assert_eq!(row.author, None);
    assert_eq!(logs(&rig.read(&mut ana)).len(), 1);
    assert_eq!(ana.editor.text(), "words\nmore");
    // What is stored later is not that mark again.
    let update = ana.editor.add_block(2, "c", "later");
    rig.send(&ana, update);
    assert_eq!(rig.freeze().marks().count(), 0);
}

/// A page without a letter has nothing that a thread could be about. The plan is refused, and neither a row nor
/// its receipt is left to be stored: so nothing can say that a thread is marked which is not.
#[test]
fn a_mark_on_no_text_is_refused_and_nothing_says_that_it_is_there() {
    let mut rig = Rig::new();
    let _ana = rig.join(1, 1);
    let (plan, _) = marking(1);
    ask(&mut rig, 1, plan);
    let refused = EditRefused::Refused(EditRefusal::EmptyRange);
    assert_eq!(answers(&mut rig), [(1, Err(refused))]);
    assert!(!rig.has_unsaved(), "no batch is left that could say so");
}

/// Whoever is to agree to a mark is told how many words get it. The room says which text that is, also of
/// what nobody has stored yet, and nobody is answered anything because of it.
#[test]
fn a_room_says_which_text_a_mark_would_lie_on() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let (nothing, _) = rig.room.words_between(&TextRange::everything());
    assert_eq!(nothing, Err(EditRefused::Refused(EditRefusal::EmptyRange)));
    let update = ana.editor.add_block(0, "a", "two words");
    rig.send(&ana, update);
    rig.save_all();
    let update = ana.editor.add_block(1, "b", "more");
    rig.send(&ana, update);

    let (words, outputs) = rig.room.words_between(&TextRange::everything());
    assert_eq!(words.unwrap(), ["two words", "more"]);
    assert!(outputs.is_empty(), "{outputs:?}");
    assert_eq!(answers(&mut rig), []);
}

/// A program names words by what they say. They are looked for in the document that people type into, so the mark
/// lies on the very words, whatever has not been stored yet.
#[test]
fn a_room_finds_the_words_that_somebody_has_quoted() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "“two” words");
    rig.send(&ana, update);
    rig.save_all();
    let update = ana.editor.add_block(1, "b", "two more");
    rig.send(&ana, update);

    let names = Names::default();
    for (quote, words) in [("two more", "two more"), ("\"two\" w", "“two” w")] {
        let (range, outputs) = rig.room.range_of(quote, &names);
        assert!(outputs.is_empty(), "{outputs:?}");
        let (found, _) = rig.room.words_between(&range.unwrap());
        assert_eq!(found.unwrap(), [words]);
    }
    let (twice, _) = rig.room.range_of("two", &names);
    let Err(QuoteRefused::Quote(QuoteError::NotOne(NotOne::Several { found, .. }))) = twice else {
        panic!("{twice:?}");
    };
    assert_eq!(found, 2);
    assert_eq!(answers(&mut rig), []);
}

/// A document that breaks while it is asked for its words is read again, as after any other fault: else whoever
/// asks would hear that the page is busy until somebody changes it.
#[test]
fn a_document_that_breaks_when_it_is_read_is_loaded_again() {
    let mut rig: Rig<Fragile> = Rig::open(Db::new(), Policy::default());
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", CRACK);
    rig.send(&ana, update);
    rig.save_all();
    let (words, outputs) = rig.room.words_between(&TextRange::everything());
    assert_eq!(words, Err(EditRefused::Busy));
    let is_fault = |it: &Output| matches!(it, Output::Reload(ReloadReason::Fault(_)));
    assert!(outputs.iter().any(is_fault), "{outputs:?}");
    assert!(rig.room.is_waiting());
}
