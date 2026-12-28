//! A mark over the text between two places, and how much text that may be.

use zettel_api::ThreadId;
use zettel_doc::blocks::{COMMENT_RANGE, comment_mark};
use zettel_doc::engine::{
    Anchor, DocEngine, Edit, EditError, EditRefusal, Mark, MarkName, Node, NodePath, OctoEngine,
    RangeLimit, TextRange,
};

use crate::crafted::Bytes;
use crate::documents::{block, empty, everything, insert};

/// The client of every page here.
const WRITER: u64 = 1_000;

/// A page with these blocks, each inserted by itself: a block of `n` letters takes `n + 2` clocks, one for
/// its element, one for its text and then one for each letter.
fn page(texts: &[&str]) -> OctoEngine {
    let mut engine = empty(WRITER);
    for (index, text) in texts.iter().enumerate() {
        insert(&mut engine, index, vec![block(text).into()]);
    }
    engine
}

/// The place before the letter at `clock`.
fn before(clock: u64) -> Anchor {
    Anchor::decode(&Bytes::default().uints([0, WRITER, clock]).0).unwrap()
}

/// The place after the letter at `clock`.
fn after(clock: u64) -> Anchor {
    let bytes = Bytes::default().uints([0, WRITER, clock]).raw(&[0x41]);
    Anchor::decode(&bytes.0).unwrap()
}

fn add(range: TextRange, mark: &Mark, most: RangeLimit) -> Edit {
    Edit::AddMark {
        range,
        mark: mark.clone(),
        most,
    }
}

fn refused(engine: &mut OctoEngine, edit: &Edit) -> EditRefusal {
    let stored = everything(engine);
    let Err(EditError::Refused(refusal)) = engine.edit(engine.revision(), edit) else {
        panic!("expected a refusal");
    };
    assert_eq!(everything(engine), stored);
    refusal
}

/// The text under a mark, with `|` between the texts that it covers.
fn marked(engine: &OctoEngine, name: &MarkName) -> String {
    fn collect(nodes: &[Node], name: &MarkName, texts: &mut Vec<String>) {
        for node in nodes {
            match node {
                Node::Element(element) => collect(&element.children, name, texts),
                Node::Text(runs) => {
                    let runs = runs.iter().filter(|run| run.marks.contains_key(name));
                    texts.push(runs.map(|run| run.text.as_str()).collect());
                }
                Node::Foreign => {}
            }
        }
    }
    let mut texts = Vec::new();
    collect(&engine.tree().unwrap().children, name, &mut texts);
    texts.retain(|text| !text.is_empty());
    texts.join("|")
}

fn comment() -> Mark {
    comment_mark(ThreadId::generate())
}

#[test]
fn a_mark_goes_on_as_much_text_as_a_comment_may_be_about_and_on_no_more() {
    let (units, texts) = (COMMENT_RANGE.units, COMMENT_RANGE.texts);
    assert_eq!((units, texts), (5_000, 100));
    let too_long = EditRefusal::RangeTooLong {
        most: COMMENT_RANGE,
    };
    let whole = |mark: &Mark| add(TextRange::everything(), mark, COMMENT_RANGE);
    let mark = comment();

    // Exactly as many units in exactly as many texts.
    let line = "a".repeat(units / texts);
    let lines = vec![line.as_str(); texts];
    let mut full = page(&lines);
    assert!(full.edit(full.revision(), &whole(&mark)).unwrap().is_some());
    assert_eq!(marked(&full, &mark.name), lines.join("|"));

    // One unit more, in the same number of texts.
    let longer = line.clone() + "b";
    let mut lines = vec![line.as_str(); texts];
    lines[texts / 2] = &longer;
    assert_eq!(refused(&mut page(&lines), &whole(&mark)), too_long);

    // One text more, with far fewer units.
    let mut many = page(&vec!["a"; texts + 1]);
    assert_eq!(refused(&mut many, &whole(&mark)), too_long);

    // Units are those of UTF-16, as in the browser: this letter is two of them, and four bytes.
    let fire = "\u{1f525}";
    let mut letters = page(&[&fire.repeat(units / 2)]);
    let edit = whole(&mark);
    assert!(letters.edit(letters.revision(), &edit).unwrap().is_some());
    let mut one_more = page(&[&(fire.repeat(units / 2) + "a")]);
    assert_eq!(refused(&mut one_more, &whole(&mark)), too_long);

    // Whoever asks says how much, and less is less.
    let few = RangeLimit { units: 3, texts: 1 };
    let short = EditRefusal::RangeTooLong { most: few };
    let edit = |most| add(TextRange::everything(), &mark, most);
    assert_eq!(refused(&mut page(&["abcd"]), &edit(few)), short);
    assert_eq!(refused(&mut page(&["a", "b"]), &edit(few)), short);
    let mut fits = page(&["abc"]);
    assert!(fits.edit(fits.revision(), &edit(few)).unwrap().is_some());
}

#[test]
fn a_range_goes_over_several_blocks_from_one_letter_to_another() {
    // The letters of the three blocks are at the clocks 2 to 4, 7 to 9 and 12 to 14.
    let mut engine = page(&["abc", "def", "ghi"]);
    let mark = comment();
    let range = TextRange {
        start: before(3),
        end: after(12),
    };
    let edit = add(range.clone(), &mark, COMMENT_RANGE);
    assert!(engine.edit(engine.revision(), &edit).unwrap().is_some());
    assert_eq!(marked(&engine, &mark.name), "bc|def|g");

    // The limit is about the text in the range, and not about the page around it.
    let other = comment();
    let exactly = RangeLimit { units: 6, texts: 3 };
    let edit = add(range.clone(), &other, exactly);
    assert!(engine.edit(engine.revision(), &edit).unwrap().is_some());
    assert_eq!(marked(&engine, &other.name), "bc|def|g");
    for most in [
        RangeLimit { units: 5, texts: 3 },
        RangeLimit { units: 6, texts: 2 },
    ] {
        let refusal = refused(&mut engine, &add(range.clone(), &comment(), most));
        assert_eq!(refusal, EditRefusal::RangeTooLong { most });
    }
}

#[test]
fn a_range_without_text_and_one_whose_ends_are_gone_are_refused() {
    let mut engine = page(&["abc", "def"]);
    let mark = comment();
    let on = |start, end| add(TextRange { start, end }, &mark, COMMENT_RANGE);
    // Nothing between the two ends, and the end before the start.
    for empty in [
        on(before(3), before(3)),
        on(after(2), before(3)),
        on(after(3), before(3)),
        on(before(8), after(2)),
    ] {
        assert_eq!(refused(&mut engine, &empty), EditRefusal::EmptyRange);
    }
    let whole = TextRange::everything();
    let backwards = on(whole.end.clone(), whole.start.clone());
    assert_eq!(refused(&mut engine, &backwards), EditRefusal::EmptyRange);
    let everything = add(TextRange::everything(), &mark, COMMENT_RANGE);
    assert_eq!(
        refused(&mut page(&[""]), &everything),
        EditRefusal::EmptyRange
    );
    assert_eq!(
        refused(&mut empty(WRITER), &everything),
        EditRefusal::EmptyRange
    );

    // An end that was never there.
    let nowhere = on(before(3), after(400));
    assert_eq!(refused(&mut engine, &nowhere), EditRefusal::RangeGone);

    // Both ends are in the second block, and then somebody deletes it.
    let inside = || on(before(7), after(9));
    let mut other = page(&["abc", "def"]);
    assert!(other.edit(other.revision(), &inside()).unwrap().is_some());
    assert_eq!(marked(&other, &mark.name), "def");
    let delete = Edit::Replace {
        parent: NodePath::ROOT,
        range: 1..2,
        nodes: Vec::new(),
    };
    engine.edit(engine.revision(), &delete).unwrap();
    assert_eq!(refused(&mut engine, &inside()), EditRefusal::RangeGone);
    // One end is left: the other one decides.
    let half = on(before(3), after(9));
    assert_eq!(refused(&mut engine, &half), EditRefusal::RangeGone);
}

#[test]
fn a_mark_is_taken_off_a_whole_document_wherever_it_is() {
    let lines = vec!["abc"; 300];
    let mut engine = page(&lines);
    let (mark, other) = (comment(), comment());
    let plain = engine.tree().unwrap();
    // On the second block and the third one, and another thread on the same words.
    let range = TextRange {
        start: before(7),
        end: after(13),
    };
    for mark in [&mark, &other] {
        let edit = add(range.clone(), mark, COMMENT_RANGE);
        engine.edit(engine.revision(), &edit).unwrap();
    }
    let with_other = {
        let mut engine = page(&lines);
        let edit = add(range, &other, COMMENT_RANGE);
        engine.edit(engine.revision(), &edit).unwrap();
        engine.tree().unwrap()
    };

    let remove = |name: &MarkName| Edit::RemoveMark {
        range: TextRange::everything(),
        name: name.clone(),
    };
    let update = engine.edit(engine.revision(), &remove(&mark.name)).unwrap();
    // Only the two texts that had it are written into, so the other 298 cost nothing.
    assert!(update.unwrap().len() < 200);
    assert_eq!(engine.tree().unwrap(), with_other);
    // It is gone, and taking it off again is no edit.
    let revision = engine.revision();
    assert_eq!(engine.edit(revision, &remove(&mark.name)).unwrap(), None);
    assert_eq!(engine.revision(), revision);
    assert!(
        engine
            .edit(revision, &remove(&other.name))
            .unwrap()
            .is_some()
    );
    assert_eq!(engine.tree().unwrap(), plain);

    // Nor is it one in a document without any text.
    let mut no_text = empty(WRITER);
    let revision = no_text.revision();
    assert_eq!(no_text.edit(revision, &remove(&mark.name)).unwrap(), None);
}
