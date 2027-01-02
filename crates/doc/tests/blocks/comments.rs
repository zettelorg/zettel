//! Where the comments of a page are, as its blocks say it.

use zettel_api::{Block, BlockContent, Inline, Mark, ThreadId};
use zettel_doc::blocks::{COMMENT_RANGE, canonical_line, comment_mark, read, replace};
use zettel_doc::engine::{
    Attributes, DocEngine, Edit, Element, MarkName, Node, OctoEngine, TextRange, TextRun,
};

use crate::support::{make, page, text, thread};

fn line_of(runs: Vec<TextRun>) -> Node {
    let mut block = Element::new("textBlock");
    block.children = vec![Node::Text(runs)];
    block.into()
}

fn with_comment(text: &str, id: ThreadId) -> TextRun {
    let mark = comment_mark(id);
    TextRun::new(text).with_mark(mark.name, mark.attributes)
}

/// Every line of a page, in order.
fn lines(blocks: &[Block]) -> Vec<&[Inline]> {
    fn line(block: &Block) -> &[Inline] {
        let BlockContent::Paragraph { text } = &block.content else {
            panic!("{:?} is no paragraph", block.content)
        };
        text.as_slice()
    }
    blocks.iter().map(line).collect()
}

/// The threads that a page reads as having a comment of, each as often as a piece of text has it.
fn threads(page: &OctoEngine) -> Vec<ThreadId> {
    let blocks = read(&page.tree().unwrap());
    let marks = lines(&blocks)
        .into_iter()
        .flatten()
        .flat_map(|inline| match inline {
            Inline::Text { marks, .. } => marks.clone(),
            Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => Vec::new(),
        });
    let thread = |mark| match mark {
        Mark::Comment { thread_id } => Some(thread_id),
        Mark::Bold
        | Mark::Italic
        | Mark::Underline
        | Mark::Strike
        | Mark::Code
        | Mark::Math
        | Mark::Link { .. }
        | Mark::Color { .. } => None,
    };
    marks.filter_map(thread).collect()
}

/// A thread has one name: the browser of anybody who may edit can write its id under another one, and that
/// is no mark of the thread. So RemoveMark by that name takes off everything that reads as the thread.
#[test]
fn remove_mark_by_the_name_of_a_thread_takes_off_everything_that_reads_as_the_thread() {
    let id = thread("t");
    let ours = comment_mark(id);
    let spelled = ours.attributes.clone();
    let mut with_more = spelled.clone();
    with_more.insert("resolved".to_owned(), true.into());
    let another_hash = MarkName::overlapping("comment", &[("threadId", Some("another"))]);
    let two = [("threadId", Some("x")), ("resolved", Some("y"))];
    let by_hand: Vec<(MarkName, Attributes)> = vec![
        (MarkName::plain("comment"), spelled.clone()),
        (another_hash, spelled.clone()),
        (MarkName::overlapping("comment", &two), with_more.clone()),
        // Its own name, and more in it than the thread.
        (ours.name.clone(), with_more),
    ];
    let run = |(name, attributes): &(MarkName, Attributes)| {
        TextRun::new("words").with_mark(name.clone(), attributes.clone())
    };
    // None of them is a comment of the thread, alone or beside its mark.
    for mark in &by_hand {
        let alone = page(vec![line_of(vec![run(mark)])]);
        assert_eq!(threads(&alone), [], "{mark:?}");
    }
    let mut nodes: Vec<Node> = by_hand
        .iter()
        .map(|mark| line_of(vec![run(mark)]))
        .collect();
    nodes.push(line_of(vec![
        TextRun::new("some "),
        with_comment("words", id),
        TextRun::new(" and "),
        with_comment("more", id),
    ]));
    nodes.push(line_of(vec![with_comment("and here", id)]));
    let other = thread("other");
    nodes.push(line_of(vec![with_comment("another one", other)]));
    let mut page = page(nodes);
    assert_eq!(threads(&page), [id, id, id, other]);

    let remove = Edit::RemoveMark {
        range: TextRange::everything(),
        name: ours.name,
    };
    make(&mut page, &[remove]);
    assert_eq!(threads(&page), [other]);
}

/// The text of a line with and without a comment on a part of it, at every place where the comment can end.
#[test]
fn a_comment_that_ends_inside_an_end_of_a_line_adds_no_line() {
    let id = thread("t");
    let without = |blocks: &[Block]| {
        let line = lines(blocks)[0].to_vec();
        let plain = line.into_iter().map(|inline| match inline {
            Inline::Text { text, .. } => Inline::Text {
                text,
                marks: Vec::new(),
            },
            other @ (Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. }) => other,
        });
        canonical_line(&plain.collect::<Vec<_>>())
    };
    for words in [
        "one\r\ntwo",
        "one\r\r\n\ntwo\r",
        "\r\none\n\rtwo\r\n",
        "one\r\0\ntwo\0\r\0\0\n",
        "\0\r\0",
    ] {
        let plain = page(vec![line_of(vec![TextRun::new(words)])]);
        let plain = read(&plain.tree().unwrap());
        assert_eq!(without(&plain), lines(&plain)[0], "{words:?}");
        for (end, _) in words.char_indices().skip(1) {
            let (commented, rest) = words.split_at(end);
            let runs = vec![with_comment(commented, id), TextRun::new(rest)];
            let commented = read(&page(vec![line_of(runs)]).tree().unwrap());
            assert_eq!(without(&commented), lines(&plain)[0], "{words:?} at {end}");
        }
    }
    // And that is one end of a line.
    let one_break = read(
        &page(vec![line_of(vec![TextRun::new("one\r\ntwo")])])
            .tree()
            .unwrap(),
    );
    assert_eq!(
        lines(&one_break)[0],
        [text("one"), Inline::LineBreak, text("two")]
    );
}

/// A browser can write more comment marks on a letter than the server puts there. Every reader gets the same
/// ones of them, and no piece of a line has more.
#[test]
fn of_more_comments_on_a_letter_than_may_be_there_everybody_reads_the_same_first_ones() {
    let most = COMMENT_RANGE.overlap;
    let ids: Vec<ThreadId> = (0..most + 10).map(|_| ThreadId::generate()).collect();
    let mut sorted = ids.clone();
    sorted.sort();
    let run = |ids: &[ThreadId]| {
        ids.iter().fold(TextRun::new("words"), |run, id| {
            let mark = comment_mark(*id);
            run.with_mark(mark.name, mark.attributes)
        })
    };
    let backwards: Vec<_> = ids.iter().rev().copied().collect();
    for written in [&ids, &backwards] {
        let page = page(vec![line_of(vec![run(written)])]);
        assert_eq!(threads(&page), sorted[..most]);
    }
    // As many as may be there are all read.
    let page = page(vec![line_of(vec![run(&sorted[5..5 + most])])]);
    assert_eq!(threads(&page), sorted[5..5 + most]);
}

/// Whoever changes a line through its blocks writes what was read of it. The comments that nobody reads go off
/// the text that is written, so none of them is read in place of one that was taken off.
#[test]
fn a_line_that_is_written_keeps_none_of_the_comments_that_nobody_reads() {
    let most = COMMENT_RANGE.overlap;
    let mut ids: Vec<ThreadId> = (0..most + 10).map(|_| ThreadId::generate()).collect();
    ids.sort();
    let run = ids.iter().fold(TextRun::new("some words"), |run, id| {
        let mark = comment_mark(*id);
        run.with_mark(mark.name, mark.attributes)
    });
    let mut page = page(vec![
        line_of(vec![run]),
        line_of(vec![with_comment("other", ids[0])]),
    ]);
    let tree = page.tree().unwrap();
    let mut wanted = read(&tree);
    // Without the first thread, which is the only change.
    let comments = |ids: &[ThreadId]| {
        let comment = |id: &ThreadId| Mark::Comment { thread_id: *id };
        ids.iter().map(comment).collect::<Vec<_>>()
    };
    let words = |ids: &[ThreadId]| BlockContent::Paragraph {
        text: vec![crate::support::marked("some words", &comments(ids))],
    };
    assert_eq!(wanted[0].content, words(&ids[..most]));
    wanted[0].content = words(&ids[1..most]);
    let edits = replace(&tree, &wanted).unwrap();
    make(&mut page, &edits);
    assert_eq!(threads(&page), [&ids[1..most], &ids[..1]].concat());
    // And the document has no other mark on those words.
    let tree = page.tree().unwrap();
    let Some(Node::Element(line)) = tree.children.first() else {
        panic!("a line");
    };
    let [Node::Text(runs)] = line.children.as_slice() else {
        panic!("one text");
    };
    assert_eq!(runs.iter().map(|run| run.marks.len()).max(), Some(most - 1));
}
