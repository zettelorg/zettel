//! How many marks of one kind lie on the same text, and what that costs whoever reads it.

use std::collections::BTreeSet;

use zettel_api::{BlockContent, Inline, ThreadId};
use zettel_doc::blocks::{COMMENT_RANGE, comment_mark, held, read};
use zettel_doc::engine::{
    Beside, DocEngine, Edit, EditRefusal, Mark, OctoEngine, RangeLimit, TextRange,
};

use crate::crafted::{Bytes, ELEMENT, FORMAT, HAS_LEFT, STRING, TEXT, TYPE};
use crate::documents::loaded;
use crate::ranges::{add, after, before, comment, marked, page, refused};

/// Whoever adds a mark says which of the others count beside it. One that is not among them is the mark of
/// nothing: it stays where it is, and takes no room.
#[test]
fn only_the_marks_that_count_take_room_on_a_letter() {
    let most = RangeLimit {
        overlap: 2,
        ..COMMENT_RANGE
    };
    let whole = |mark: &Mark, beside| Edit::AddMark {
        range: TextRange::everything(),
        mark: mark.clone(),
        most,
        beside,
    };
    let mut engine = page(&["abc"]);
    let (kept, left, new) = (comment(), comment(), comment());
    for mark in [&kept, &left] {
        let edit = whole(mark, Beside::Every);
        assert!(engine.edit(engine.revision(), &edit).unwrap().is_some());
    }
    let too_many = EditRefusal::TooManyMarks { most };
    assert_eq!(refused(&mut engine, &whole(&new, Beside::Every)), too_many);
    let both = [&kept, &left].map(|mark| mark.name.clone());
    let both = Beside::Only(both.into_iter().collect());
    assert_eq!(refused(&mut engine, &whole(&new, both)), too_many);

    let one = Beside::Only([kept.name.clone()].into_iter().collect());
    let edit = whole(&new, one);
    assert!(engine.edit(engine.revision(), &edit).unwrap().is_some());
    for mark in [&kept, &left, &new] {
        assert_eq!(marked(&engine, &mark.name), "abc");
    }
    // Nothing counts beside one whose others are all nobody's.
    let alone = whole(&comment(), Beside::Only(BTreeSet::new()));
    assert!(engine.edit(engine.revision(), &alone).unwrap().is_some());
}

#[test]
fn no_more_marks_of_one_kind_go_on_a_letter_than_the_limit_says() {
    // The letters are at the clocks 2 to 7.
    let mut engine = page(&["abcdef"]);
    let most = RangeLimit {
        overlap: 3,
        ..COMMENT_RANGE
    };
    let on = |from, to, mark: &Mark| {
        let range = TextRange {
            start: before(from),
            end: after(to),
        };
        add(range, mark, most)
    };
    let marks = [comment(), comment(), comment()];
    for (mark, (from, to)) in marks.iter().zip([(2, 4), (3, 5), (4, 7)]) {
        let edit = on(from, to, mark);
        assert!(engine.edit(engine.revision(), &edit).unwrap().is_some());
    }
    // Only "c" has three of them, and a fourth goes on any text without it.
    let too_many = EditRefusal::TooManyMarks { most };
    let fourth = comment();
    assert_eq!(refused(&mut engine, &on(2, 7, &fourth)), too_many);
    assert_eq!(refused(&mut engine, &on(4, 4, &fourth)), too_many);
    for (from, to) in [(2, 3), (5, 7)] {
        let edit = on(from, to, &fourth);
        assert!(engine.edit(engine.revision(), &edit).unwrap().is_some());
    }
    assert_eq!(marked(&engine, &fourth.name), "abdef");
    // A mark of another kind is not counted, and one that is there already is not one more.
    let bold = Mark::plain("bold");
    let note = Mark::overlapping("note", &[("id", Some("n"))]);
    for mark in [&bold, &note] {
        let edit = on(2, 7, mark);
        assert!(engine.edit(engine.revision(), &edit).unwrap().is_some());
    }
    engine
        .edit(engine.revision(), &on(2, 4, &marks[0]))
        .unwrap();
    assert_eq!(refused(&mut engine, &on(4, 4, &fourth)), too_many);
    // With one of them gone there is room again.
    let remove = Edit::RemoveMark {
        range: TextRange::everything(),
        name: marks[1].name.clone(),
    };
    engine.edit(engine.revision(), &remove).unwrap();
    let edit = on(4, 4, &fourth);
    assert!(engine.edit(engine.revision(), &edit).unwrap().is_some());
    assert_eq!(marked(&engine, &fourth.name), "abcdef");
}

/// Each comment of many on the same words costs every reader one more mark on each piece of them, so the
/// blocks of such a page grew with the square of their number.
#[test]
fn as_many_comments_as_may_be_about_one_letter_go_on_it_and_no_more() {
    assert_eq!(COMMENT_RANGE.overlap, 20);
    let letters = "a".repeat(100);
    let mut engine = page(&[&letters]);
    let about = |nth: u64| TextRange {
        start: before(2 + nth),
        end: after(2 + nth + 50),
    };
    for nth in 0..20 {
        let edit = add(about(nth), &comment(), COMMENT_RANGE);
        assert!(engine.edit(engine.revision(), &edit).unwrap().is_some());
    }
    let one_more = add(about(20), &comment(), COMMENT_RANGE);
    let too_many = EditRefusal::TooManyMarks {
        most: COMMENT_RANGE,
    };
    assert_eq!(refused(&mut engine, &one_more), too_many);
    // Behind the last letter that all of them are about there is room.
    let behind = TextRange {
        start: before(2 + 51),
        end: after(101),
    };
    let edit = add(behind, &comment(), COMMENT_RANGE);
    assert!(engine.edit(engine.revision(), &edit).unwrap().is_some());
}

/// Client 1 writes one line of `letters` letters by hand, with a comment mark of its own for each of `threads`
/// threads: each is about `threads` letters, and begins one letter further on than the one before.
fn written_by_hand(threads: usize, letters: usize) -> OctoEngine {
    let ids: Vec<ThreadId> = (0..threads).map(|_| ThreadId::generate()).collect();
    let structs = 2 + 2 * letters as u64;
    let update = Bytes::default().uints([1, structs, 1, 0]);
    let update = update.item(TYPE).in_root().uint(ELEMENT).text("textBlock");
    let mut update = update.item(TYPE).in_item(1, 0).uint(TEXT);
    for letter in 0..letters {
        // Before each letter one mark begins or ends, or one that is not there ends once more.
        let id = ids[letter % threads];
        let held = match letter < threads {
            true => format!(r#"{{"threadId":"{}"}}"#, id.0),
            false => "null".to_owned(),
        };
        let mark = comment_mark(id);
        let clock = 2 + 2 * letter as u64;
        update = match letter {
            0 => update.item(FORMAT).in_item(1, 1),
            _ => update.item(HAS_LEFT | FORMAT).uints([1, clock - 1]),
        };
        update = update.text(mark.name.as_str()).text(&held);
        update = update.item(HAS_LEFT | STRING).uints([1, clock]).text("a");
    }
    loaded(None, &[update.uint(0).0])
}

/// The page of a review: 500 threads on 1,000 letters. No `AddMark` makes it any more, but a browser can
/// write it. Its blocks grew with the square of the threads, 17.5 MB as JSON from a document of 62 KB. Now
/// no piece of a line has more comments than may be about one letter, and the blocks grow with the text.
#[test]
fn the_blocks_of_a_page_with_many_comments_on_the_same_words_grow_with_its_text() {
    let page = written_by_hand(500, 1_000);
    let document = page.encode_snapshot().unwrap().into_bytes().len();
    let tree = page.tree().unwrap();
    let blocks = read(&tree);
    let [block] = blocks.as_slice() else {
        panic!("one block");
    };
    let BlockContent::Paragraph { text } = &block.content else {
        panic!("a paragraph");
    };
    let comments = |inline: &Inline| match inline {
        Inline::Text { marks, .. } => marks.len(),
        Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => 0,
    };
    let most = COMMENT_RANGE.overlap;
    assert_eq!(text.iter().map(comments).max(), Some(most));
    let letters: usize = text
        .iter()
        .map(|inline| match inline {
            Inline::Text { text, .. } => text.len(),
            Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => 0,
        })
        .sum();
    assert_eq!(letters, 1_000);

    let json = serde_json::to_string(&blocks).unwrap().len();
    println!(
        "document {document} bytes; blocks {json} bytes as JSON in {} pieces, {} bytes held",
        text.len(),
        held(&blocks)
    );
    // A piece of a line is its text and at most twenty marks, each of 70 bytes as JSON.
    assert!(json <= text.len() * (most * 70 + 40) + 1_000, "{json}");
    assert!(json < 16 * document, "{json} of {document}");
}
