//! Places of the tree, tied to the letters that stand there.

use zettel_doc::blocks::COMMENT_RANGE;
use zettel_doc::engine::{
    Anchor, DocEngine, EditError, EditRefusal, Element, NodePath, OctoEngine, TextPlace, TextRange,
    TextRun,
};

use crate::documents::{block, empty, insert};
use crate::ranges::{after, before, page};

fn place<const N: usize>(text: [usize; N], offset: usize) -> TextPlace {
    TextPlace {
        text: NodePath::from(text),
        offset,
    }
}

fn between(
    engine: &OctoEngine,
    start: TextPlace,
    end: TextPlace,
) -> Result<TextRange, EditRefusal> {
    match engine.range_between(engine.revision(), &(start..end)) {
        Ok(range) => Ok(range),
        Err(EditError::Refused(refusal)) => Err(refusal),
        Err(EditError::Fault(fault)) => panic!("{fault}"),
    }
}

fn text(engine: &OctoEngine, range: &TextRange) -> Vec<String> {
    engine.text_to_mark(range, COMMENT_RANGE).unwrap()
}

/// What is typed right in front of the first letter, or right behind the last one, is not in the range.
#[test]
fn a_range_is_held_by_its_first_letter_and_its_last_one() {
    // The letters of the two blocks are at the clocks 2 to 4 and 7 to 9.
    let engine = page(&["abc", "def"]);
    let range = between(&engine, place([0, 0], 1), place([1, 0], 2)).unwrap();
    let letters = TextRange {
        start: before(3),
        end: after(8),
    };
    assert_eq!(range, letters);
    assert_eq!(text(&engine, &range), ["bc", "de"]);
    let one = between(&engine, place([0, 0], 1), place([0, 0], 2)).unwrap();
    assert_eq!(text(&engine, &one), ["b"]);
}

/// A letter of two units is one letter.
#[test]
fn no_range_begins_or_ends_inside_of_a_letter() {
    let engine = page(&["a\u{1f525}b"]);
    let fire = between(&engine, place([0, 0], 1), place([0, 0], 3)).unwrap();
    assert_eq!(text(&engine, &fire), ["\u{1f525}"]);
    let inside = EditRefusal::InsideCharacter { at: 2 };
    let refused = between(&engine, place([0, 0], 2), place([0, 0], 3));
    assert_eq!(refused, Err(inside.clone()));
    let refused = between(&engine, place([0, 0], 1), place([0, 0], 2));
    assert_eq!(refused, Err(inside));
}

/// A line with a break in it has a text on each side.
#[test]
fn a_range_goes_over_what_is_no_text() {
    let mut engine = empty(1_000);
    let line = block("one ")
        .with_child(Element::new("hardBreak"))
        .with_child(TextRun::new("two"));
    insert(&mut engine, 0, vec![line.into()]);
    let range = between(&engine, place([0, 0], 0), place([0, 2], 3)).unwrap();
    assert_eq!(text(&engine, &range), ["one ", "two"]);
}

#[test]
fn a_place_without_a_letter_or_of_an_older_tree_is_refused() {
    let mut engine = page(&["abc", ""]);
    let of = |start, end| between(&engine, start, end);
    assert_eq!(
        of(place([0, 0], 3), place([0, 0], 3)),
        Err(EditRefusal::EmptyRange)
    );
    assert_eq!(
        of(place([0, 0], 0), place([0, 0], 0)),
        Err(EditRefusal::EmptyRange)
    );
    assert_eq!(
        of(place([0, 0], 0), place([1, 0], 0)),
        Err(EditRefusal::EmptyRange)
    );
    let len = 3;
    assert_eq!(
        of(place([0, 0], 0), place([0, 0], 4)),
        Err(EditRefusal::TextOutOfRange { len })
    );
    assert_eq!(
        of(place([0, 0], 4), place([0, 0], 3)),
        Err(EditRefusal::TextOutOfRange { len })
    );
    assert_eq!(
        of(place([0, 7], 0), place([0, 0], 3)),
        Err(EditRefusal::NoSuchText)
    );
    assert_eq!(
        of(place([7, 0], 0), place([0, 0], 3)),
        Err(EditRefusal::NoSuchElement)
    );

    let read = engine.revision();
    insert(&mut engine, 0, vec![block("new").into()]);
    let old = engine.range_between(read, &(place([0, 0], 0)..place([0, 0], 1)));
    assert_eq!(old, Err(EditRefusal::Outdated.into()));
}

/// The bytes are those of Yjs, which the browsers read.
#[test]
fn an_anchor_is_written_as_it_is_read() {
    let everything = TextRange::everything();
    let hex = |anchor: &Anchor| -> String {
        let bytes = anchor.encode().into_iter();
        bytes.map(|byte| format!("{byte:02x}")).collect()
    };
    assert_eq!(hex(&everything.start), "010764656661756c7441");
    assert_eq!(hex(&everything.end), "010764656661756c7400");
    let of_type = Anchor::decode(&[2, 5, 7, 0]).unwrap();
    let largest = Anchor::decode(&{
        let mut bytes = vec![0];
        bytes.extend([[0xff; 7].as_slice(), &[0x0f]].concat());
        bytes.extend([[0xff; 7].as_slice(), &[0x0f], &[0x41]].concat());
        bytes
    })
    .unwrap();
    let anchors = [
        everything.start,
        everything.end,
        of_type,
        largest,
        before(300),
        after(300),
    ];
    for anchor in anchors {
        assert_eq!(Anchor::decode(&anchor.encode()), Ok(anchor));
    }
}
