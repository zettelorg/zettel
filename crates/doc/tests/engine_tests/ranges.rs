//! A mark over the text between two places, and how much text that may be.

use zettel_api::ThreadId;
use zettel_doc::blocks::{COMMENT_RANGE, comment_mark};
use zettel_doc::engine::{
    Anchor, DocEngine, Edit, EditError, EditRefusal, Element, Mark, MarkName, Node, NodePath,
    OctoEngine, RangeLimit, TextRange, TextRun,
};

use crate::crafted::{Bytes, ELEMENT, FORMAT, HAS_LEFT, STRING, TEXT, TYPE};
use crate::documents::{block, empty, everything, insert, loaded};

/// The client of every page here.
const WRITER: u64 = 1_000;

/// A page with these blocks, each inserted by itself: a block of `n` letters takes `n + 2` clocks, one for
/// its element, one for its text and then one for each letter.
pub(crate) fn page(texts: &[&str]) -> OctoEngine {
    let mut engine = empty(WRITER);
    for (index, text) in texts.iter().enumerate() {
        insert(&mut engine, index, vec![block(text).into()]);
    }
    engine
}

/// The place before the letter at `clock`.
pub(crate) fn before(clock: u64) -> Anchor {
    Anchor::decode(&Bytes::default().uints([0, WRITER, clock]).0).unwrap()
}

/// The place after the letter at `clock`.
pub(crate) fn after(clock: u64) -> Anchor {
    let bytes = Bytes::default().uints([0, WRITER, clock]).raw(&[0x41]);
    Anchor::decode(&bytes.0).unwrap()
}

pub(crate) fn add(range: TextRange, mark: &Mark, most: RangeLimit) -> Edit {
    Edit::AddMark {
        range,
        mark: mark.clone(),
        most,
        beside: zettel_doc::engine::Beside::Every,
    }
}

pub(crate) fn refused(engine: &mut OctoEngine, edit: &Edit) -> EditRefusal {
    let stored = everything(engine);
    let Err(EditError::Refused(refusal)) = engine.edit(engine.revision(), edit) else {
        panic!("expected a refusal");
    };
    assert_eq!(everything(engine), stored);
    refusal
}

/// The text under a mark, with `|` between the texts that it covers.
pub(crate) fn marked(engine: &OctoEngine, name: &MarkName) -> String {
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

pub(crate) fn comment() -> Mark {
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
    let few = RangeLimit {
        units: 3,
        texts: 1,
        ..COMMENT_RANGE
    };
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
    let exactly = RangeLimit {
        units: 6,
        texts: 3,
        ..COMMENT_RANGE
    };
    let edit = add(range.clone(), &other, exactly);
    assert!(engine.edit(engine.revision(), &edit).unwrap().is_some());
    assert_eq!(marked(&engine, &other.name), "bc|def|g");
    for most in [
        RangeLimit {
            units: 5,
            ..exactly
        },
        RangeLimit {
            texts: 2,
            ..exactly
        },
    ] {
        let refusal = refused(&mut engine, &add(range.clone(), &comment(), most));
        assert_eq!(refusal, EditRefusal::RangeTooLong { most });
    }
}

/// Whoever asks before marking hears the very text that the mark then lies on, and the same refusals.
#[test]
fn the_text_that_a_mark_would_lie_on_is_the_text_that_it_then_lies_on() {
    let inside = TextRange {
        start: before(3),
        end: after(12),
    };
    for (range, text) in [
        (TextRange::everything(), "abc|def|ghi"),
        (inside, "bc|def|g"),
    ] {
        let mut engine = page(&["abc", "def", "ghi"]);
        let stored = everything(&engine);
        let read = engine.text_to_mark(&range, COMMENT_RANGE).unwrap();
        assert_eq!(read.join("|"), text);
        assert_eq!(everything(&engine), stored, "asking changes nothing");
        let mark = comment();
        let edit = add(range, &mark, COMMENT_RANGE);
        assert!(engine.edit(engine.revision(), &edit).unwrap().is_some());
        assert_eq!(marked(&engine, &mark.name), text);
    }
    // A letter of two units is one letter.
    let fire = "a\u{1f525}b";
    let letters = page(&[fire]);
    let read = letters.text_to_mark(&TextRange::everything(), COMMENT_RANGE);
    assert_eq!(read.unwrap(), [fire]);

    let engine = page(&["abcd"]);
    let few = RangeLimit {
        units: 3,
        texts: 1,
        ..COMMENT_RANGE
    };
    let refusal = |range: &TextRange, most| match engine.text_to_mark(range, most) {
        Err(EditError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, not {other:?}"),
    };
    let too_long = EditRefusal::RangeTooLong { most: few };
    assert_eq!(refusal(&TextRange::everything(), few), too_long);
    let nothing = TextRange {
        start: before(3),
        end: before(3),
    };
    assert_eq!(refusal(&nothing, COMMENT_RANGE), EditRefusal::EmptyRange);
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

fn code(text: &str) -> Element {
    Element::new("codeBlock").with_child(TextRun::new(text))
}

/// An editor deletes a block of code that has a mark, with all its text. So a mark over a range goes on the
/// lines in it, and code between them is left as it is.
#[test]
fn a_mark_over_code_goes_on_the_text_around_it_and_leaves_the_code_alone() {
    // The letters are at the clocks 2 to 6, 9 to 18 and 21 to 25.
    let mut engine = empty(WRITER);
    let blocks = [block("above"), code("let x = 1;"), block("below")];
    for (index, block) in blocks.into_iter().enumerate() {
        insert(&mut engine, index, vec![block.into()]);
    }
    let mark = comment();
    // The ten letters of the code count for nothing: these are the ten of the two lines, in two texts.
    let most = RangeLimit {
        units: 10,
        texts: 2,
        ..COMMENT_RANGE
    };
    let whole = add(TextRange::everything(), &mark, most);
    assert!(engine.edit(engine.revision(), &whole).unwrap().is_some());
    assert_eq!(marked(&engine, &mark.name), "above|below");

    // A range with nothing but code in it has no text for a mark, like an empty one.
    let in_code = TextRange {
        start: before(10),
        end: after(14),
    };
    let edit = add(in_code.clone(), &comment(), COMMENT_RANGE);
    assert_eq!(refused(&mut engine, &edit), EditRefusal::EmptyRange);
    let mut only_code = empty(WRITER);
    insert(&mut only_code, 0, vec![code("let x = 1;").into()]);
    let edit = add(TextRange::everything(), &comment(), COMMENT_RANGE);
    assert_eq!(refused(&mut only_code, &edit), EditRefusal::EmptyRange);

    // From inside the code to the line below it: the line.
    let other = comment();
    let from_code = TextRange {
        start: before(12),
        end: after(23),
    };
    let edit = add(from_code, &other, COMMENT_RANGE);
    assert!(engine.edit(engine.revision(), &edit).unwrap().is_some());
    assert_eq!(marked(&engine, &other.name), "bel");

    // A mark that somebody wrote on code by hand is taken off like any other.
    let by_hand = comment();
    let marked_code =
        TextRun::new("let x = 1;").with_mark(by_hand.name.clone(), by_hand.attributes);
    let mut engine = empty(WRITER);
    let code = Element::new("codeBlock").with_child(marked_code);
    insert(&mut engine, 0, vec![code.into()]);
    assert_eq!(marked(&engine, &by_hand.name), "let x = 1;");
    let remove = Edit::RemoveMark {
        range: TextRange::everything(),
        name: by_hand.name.clone(),
    };
    assert!(engine.edit(engine.revision(), &remove).unwrap().is_some());
    assert_eq!(marked(&engine, &by_hand.name), "");
}

/// Client 1 writes a block with "a", something that is no letter and "b", all of it under `mark`, and then a
/// block with "abc". The first text is at the clocks 3 to 5, the letters of the second at 8 to 10.
fn with_something_else(mark: &Mark) -> OctoEngine {
    const EMBED: u8 = 5;
    let held = r#"{"threadId":"t"}"#;
    let update = Bytes::default().uints([1, 9, 1, 0]);
    let update = update.item(TYPE).in_root().uint(ELEMENT).text("textBlock");
    let update = update.item(TYPE).in_item(1, 0).uint(TEXT);
    let update = update.item(FORMAT).in_item(1, 1);
    let update = update.text(mark.name.as_str()).text(held);
    let update = update.item(HAS_LEFT | STRING).uints([1, 2]).text("a");
    let update = update.item(HAS_LEFT | EMBED).uints([1, 3]).text("1");
    let update = update.item(HAS_LEFT | STRING).uints([1, 4]).text("b");
    let update = update.item(HAS_LEFT | TYPE).uints([1, 0, ELEMENT]);
    let update = update.text("textBlock");
    let update = update.item(TYPE).in_item(1, 6).uint(TEXT);
    let update = update.item(STRING).in_item(1, 7).text("abc").uint(0).0;
    loaded(None, &[update])
}

/// Whoever deletes a thread takes its mark off the whole page. Something in a text that is no letter, which
/// only an update made by hand puts there, must not keep the mark on the page.
#[test]
fn a_mark_is_taken_off_around_what_is_no_letter() {
    let one = |client: u64, clock: u64| Bytes::default().uints([0, client, clock]);
    let before = |clock| Anchor::decode(&one(1, clock).0).unwrap();
    let after = |clock| Anchor::decode(&one(1, clock).raw(&[0x41]).0).unwrap();
    let has = |engine: &OctoEngine, name: &MarkName| {
        let tree = format!("{:?}", engine.tree().unwrap());
        tree.contains(name.as_str())
    };
    let remove = |range, name: &MarkName| Edit::RemoveMark {
        range,
        name: name.clone(),
    };
    let by_hand = Mark::overlapping("comment", &[("threadId", Some("t"))]);
    let mut engine = with_something_else(&by_hand);
    assert!(has(&engine, &by_hand.name));
    // A mark elsewhere on that page comes off, and so does the one on the text with the other thing in it.
    let mark = comment();
    let on_b = TextRange {
        start: before(9),
        end: after(9),
    };
    let edit = add(on_b, &mark, COMMENT_RANGE);
    assert!(engine.edit(engine.revision(), &edit).unwrap().is_some());
    for name in [&mark.name, &by_hand.name] {
        let edit = remove(TextRange::everything(), name);
        assert!(engine.edit(engine.revision(), &edit).unwrap().is_some());
        assert!(!has(&engine, name));
        assert_eq!(engine.edit(engine.revision(), &edit).unwrap(), None);
    }

    // A range that ends inside such a text: the other thing counts as one unit, as Yjs counts it.
    let mut engine = with_something_else(&by_hand);
    let from_the_thing = TextRange {
        start: after(3),
        end: after(8),
    };
    let edit = remove(from_the_thing, &by_hand.name);
    assert!(engine.edit(engine.revision(), &edit).unwrap().is_some());
    assert_eq!(marked(&engine, &by_hand.name), "a");

    // No mark goes on a text with such a thing in it.
    let whole = add(TextRange::everything(), &comment(), COMMENT_RANGE);
    assert_eq!(refused(&mut engine, &whole), EditRefusal::ForeignContent);
}
