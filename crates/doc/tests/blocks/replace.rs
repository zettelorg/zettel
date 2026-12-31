//! Changing a page into another version of itself.

use zettel_api::{
    Block, BlockColor, BlockContent, HtmlHeight, Inline, LongLines, Mark, TextKind, TodoState,
};
use zettel_doc::blocks::{
    KnownThreads, WriteError, check_new, put_back_among, read, replace, write,
};
use zettel_doc::engine::{
    AttrValue, DocEngine, Edit, Element, Node, NodePath, OctoEngine, TextRun,
};

use crate::support::{
    PAGE, USER, block, block_id, commented, link, make, marked, page, paragraph, text, text_block,
    through_a_document, tree, user_id, without_ids,
};

fn node(id: &str, line: &str) -> Element {
    text_block(line).with_attribute("id", id)
}

/// Makes the changes and returns them, after checking what the page reads as.
#[track_caller]
fn change(page: &mut OctoEngine, wanted: &[Block]) -> Vec<Edit> {
    let edits = replace(&page.tree().unwrap(), wanted).unwrap();
    make(page, &edits);
    assert_eq!(read(&page.tree().unwrap()), wanted);
    edits
}

fn three() -> OctoEngine {
    page(["a", "b", "c"].map(|id| node(id, id).into()).into())
}

fn set(index: usize, name: &str, value: impl Into<AttrValue>) -> Edit {
    Edit::SetAttribute {
        element: NodePath::from([index]),
        name: name.to_owned(),
        value: value.into(),
    }
}

#[test]
fn an_equal_page_is_not_touched() {
    let mut page = page(vec![
        // Nothing here could be written, or would be written like this.
        Element::new("canvas").with_child(TextRun::new("x")).into(),
        node("a", "a")
            .with_attribute("kind", "poem")
            .with_attribute("indent", 9)
            .into(),
        node("a", "twice").with_attribute("level", 7).into(),
        Element::new("textBlock")
            .with_child(commented("b", "t"))
            .with_child(Element::new("mention").with_attribute("userId", USER))
            .into(),
        Element::new("pageBlock")
            .with_attribute("pageId", "none")
            .into(),
    ]);
    let wanted = read(&page.tree().unwrap());
    assert_eq!(wanted.len(), 4);
    assert_eq!(change(&mut page, &wanted), []);
    // Markdown has no ids.
    let edits = replace(&page.tree().unwrap(), &without_ids(&wanted));
    assert_eq!(edits.unwrap(), []);
}

#[test]
fn one_changed_word_touches_one_block() {
    let mut page = three();
    let mut wanted = read(&page.tree().unwrap());
    wanted[1].content = paragraph("new");
    let edits = change(&mut page, &wanted);
    assert_eq!(edits.len(), 1);
    let path = NodePath::from([1, 0]);
    assert!(
        matches!(&edits[0], Edit::ReplaceText { text, .. } if *text == path),
        "{edits:?}"
    );
}

#[test]
fn a_changed_attribute_is_all_that_is_set() {
    let content = |state| BlockContent::Todo {
        state,
        text: vec![text("a")],
    };
    let element = node("a", "a").with_attribute("kind", "todo");
    let mut page = page(vec![element.into()]);
    let edits = change(&mut page, &[block("a", 0, content(TodoState::Done))]);
    assert_eq!(edits, [set(0, "checked", true)]);
    let edits = change(&mut page, &[block("a", 0, content(TodoState::Open))]);
    assert_eq!(edits, [set(0, "checked", AttrValue::Null)]);
}

/// Attributes that a kind does not use stay behind when it changes, and come into force again.
#[test]
fn a_new_kind_does_not_bring_old_attributes_back() {
    // The line is a link, which each kind can be made of, also the two that show one as something else.
    let address = "https://example.org/a";
    let line = vec![marked("a", &[link(address)])];
    let written = write(&[block(
        "a",
        0,
        BlockContent::Paragraph { text: line.clone() },
    )])
    .unwrap();
    let [Node::Element(element)] = written.as_slice() else {
        panic!("one block");
    };
    let element = element
        .clone()
        .with_attribute("checked", true)
        .with_attribute("color", "rose")
        .with_attribute("level", 1)
        .with_attribute("start", 7);
    for kind in TextKind::ALL {
        let content = serde_json::json!({
            "type": kind.as_str(), "text": line, "level": "two", "state": "open", "start": null,
            "icon": null, "color": BlockColor::Grey,
        });
        let content: BlockContent = serde_json::from_value(content).unwrap();
        let mut page = page(vec![element.clone().into()]);
        let edits = change(&mut page, &[block("a", 0, content)]);
        let set_only = |edit: &Edit| matches!(edit, Edit::SetAttribute { .. });
        assert!(edits.iter().all(set_only), "{edits:?}");
    }
}

#[test]
fn blocks_are_added_removed_and_moved() {
    let mut page = three();
    let [a, b, c] = ["a", "b", "c"].map(|id| block(id, 0, paragraph(id)));
    let new = |id| block(id, 0, paragraph("new"));

    // Around what stays.
    let wanted = [
        new("1"),
        a.clone(),
        new("2"),
        b.clone(),
        c.clone(),
        new("3"),
    ];
    assert_eq!(change(&mut page, &wanted).len(), 3);
    assert_eq!(
        change(&mut page, &[a.clone(), b.clone(), c.clone()]).len(),
        3
    );
    // One block moves, not two.
    let edits = change(&mut page, &[c.clone(), a.clone(), b.clone()]);
    assert_eq!(edits.len(), 2, "{edits:?}");
    // Neighbours go in one change.
    assert_eq!(change(&mut page, std::slice::from_ref(&c)).len(), 1);
    assert_eq!(change(&mut page, &[]).len(), 1);
    assert_eq!(change(&mut page, &[a, b]).len(), 1);
}

#[test]
fn a_block_that_becomes_another_node_is_replaced() {
    let mut page = three();
    let code = BlockContent::Code {
        language: None,
        long_lines: LongLines::default(),
        text: "b".to_owned(),
    };
    let mut wanted = read(&page.tree().unwrap());
    wanted[1].content = code;
    let edits = change(&mut page, &wanted);
    assert!(
        matches!(&edits[..], [Edit::Replace { range, .. }] if *range == (1..2)),
        "{edits:?}"
    );
}

/// So what somebody types in the source meanwhile stays.
#[test]
fn code_that_is_shown_as_html_from_now_on_keeps_its_text() {
    let code = BlockContent::Code {
        language: None,
        long_lines: LongLines::default(),
        text: "<p>".to_owned(),
    };
    let html = |height: Option<u16>| BlockContent::Html {
        height: height.map(|height| HtmlHeight::try_from(height).unwrap()),
        text: "<p>".to_owned(),
    };
    let mut page = page(Vec::new());
    let mut wanted = vec![block("a", 0, code.clone())];
    change(&mut page, &wanted);
    for content in [html(None), html(Some(300)), html(None), code] {
        wanted[0].content = content;
        let edits = change(&mut page, &wanted);
        let is_attribute = |edit: &Edit| matches!(edit, Edit::SetAttribute { .. });
        assert!(
            !edits.is_empty() && edits.iter().all(is_attribute),
            "{edits:?}"
        );
        assert_eq!(read(&page.tree().unwrap()), wanted);
    }
}

#[test]
fn a_new_block_among_equal_ones_moves_none() {
    let empty = || BlockContent::Paragraph { text: Vec::new() };
    let nodes = (0..6).map(|id| node(&id.to_string(), "").into()).collect();
    let mut page = page(nodes);
    let mut wanted = without_ids(&read(&page.tree().unwrap()));
    wanted.insert(3, Block::new(paragraph("new")));
    wanted.push(Block::new(empty()));
    let edits = replace(&page.tree().unwrap(), &wanted).unwrap();
    let inserts = |edit: &Edit| matches!(edit, Edit::Replace { range, .. } if range.is_empty());
    assert!(edits.iter().all(inserts), "{edits:?}");
    make(&mut page, &edits);
    assert_eq!(without_ids(&read(&page.tree().unwrap())), wanted);
}

/// Without a look at both ends first, the new one would take the place of an old one, and so on down
/// the page.
#[test]
fn one_more_among_equal_blocks_is_one_change() {
    let lines = ["", "A", "", "B", "", "C"];
    let nodes = lines.iter().enumerate();
    let nodes = nodes.map(|(n, line)| node(&n.to_string(), line).into());
    let page = page(nodes.collect());
    let block = |line: &&str| match *line {
        "" => Block::new(BlockContent::Paragraph { text: Vec::new() }),
        line => Block::new(paragraph(line)),
    };
    let mut wanted: Vec<_> = lines.iter().map(block).collect();
    wanted.insert(0, block(&""));
    let edits = replace(&page.tree().unwrap(), &wanted).unwrap();
    assert!(
        matches!(&edits[..], [Edit::Replace { range, nodes, .. }]
            if range.is_empty() && nodes.len() == 1),
        "{edits:?}"
    );
}

/// Such content can be deleted, but not written.
#[test]
fn a_moved_block_leaves_foreign_content_behind() {
    let strange = node("a", "a").with_child(Node::Foreign).into();
    let current = tree(vec![strange, node("b", "b").into(), node("c", "c").into()]);
    let mut wanted = read(&current);
    wanted.rotate_left(1);
    let edits = replace(&current, &wanted).unwrap();
    assert_eq!(edits.len(), 2, "{edits:?}");
    let shown = format!("{edits:?}");
    assert!(!shown.contains("Foreign"), "{shown}");
}

/// This version cannot make another one of it, so the others move around it, however many they are.
#[test]
fn a_block_that_cannot_be_copied_stays_and_the_others_move() {
    let poll = |id: &str| {
        let poll = Element::new("poll").with_attribute("id", id);
        poll.with_child(TextRun::new(id)).with_child(Node::Foreign)
    };
    let line = |id: &str| node(id, id).into();
    let current = tree(vec![
        poll("p").into(),
        line("a"),
        line("b"),
        line("c"),
        poll("q").into(),
    ]);
    let have = read(&current);
    let wanted = |order: [usize; 5]| order.map(|at| have[at].clone());

    // All three lines go above the first one.
    let lines_first = wanted([1, 2, 3, 0, 4]);
    let edits = replace(&current, &lines_first).unwrap();
    assert!(!format!("{edits:?}").contains("poll"), "{edits:?}");
    let put = |edit: &Edit| {
        let Edit::Replace { range, nodes, .. } = edit else {
            panic!("{edit:?}");
        };
        (range.clone(), nodes.len())
    };
    let moved: Vec<_> = edits.iter().map(put).collect();
    assert_eq!(moved, [(1..4, 0), (0..0, 3)]);
    let known = KnownThreads::default();
    let back = put_back_among(&current, &lines_first, &known).unwrap();
    assert_eq!(back, edits);

    // Neither of the two can go past the other one. A program is told so, and a version comes back without that.
    let turned = wanted([4, 2, 1, 3, 0]);
    let refused = replace(&current, &turned);
    assert!(
        matches!(refused, Err(WriteError::Unsupported { .. })),
        "{refused:?}"
    );
    let back = put_back_among(&current, &turned, &known).unwrap();
    let as_far_as_possible = wanted([0, 2, 1, 3, 4]);
    assert_eq!(back, replace(&current, &as_far_as_possible).unwrap());
}

/// The block that has the id stays, not the one that only looks the same.
#[test]
fn a_block_without_an_id_does_not_take_one_that_is_wanted() {
    let mut page = page(vec![node("a", "x").into()]);
    let new = Block::new(paragraph("x"));
    let edits = replace(&page.tree().unwrap(), &[new, block("a", 0, paragraph("x"))]).unwrap();
    make(&mut page, &edits);
    let ids: Vec<_> = read(&page.tree().unwrap())
        .into_iter()
        .map(|block| block.id)
        .collect();
    assert_ne!(ids[0], ids[1]);
    assert_eq!(ids[1], Some(block_id("a")));
}

/// Comments cannot be made here, but correcting a word does not take one off the word next to it.
#[test]
fn a_changed_block_keeps_the_comments_it_has() {
    let element = Element::new("textBlock")
        .with_attribute("id", "a")
        .with_child(commented("one", "t"))
        .with_child(TextRun::new(" twoo"));
    let mut page = page(vec![element.into(), node("b", "b").into()]);
    let mut wanted = read(&page.tree().unwrap());
    let BlockContent::Paragraph { text: line } = &mut wanted[0].content else {
        panic!("no paragraph");
    };
    line[1] = text(" two");
    let there = read(&page.tree().unwrap());
    assert_eq!(check_new(&there, &wanted), Ok(()));
    change(&mut page, &wanted);
    let Node::Element(changed) = &page.tree().unwrap().children[0] else {
        panic!("no element");
    };
    let Node::Text(runs) = &changed.children[0] else {
        panic!("no text");
    };
    assert_eq!(runs[0], commented("one", "t"));

    // One that is not in the page cannot come in like this.
    let other = crate::support::thread("u");
    wanted[1].content = BlockContent::Paragraph {
        text: vec![marked("b", &[Mark::Comment { thread_id: other }])],
    };
    let error = replace(&page.tree().unwrap(), &wanted).unwrap_err();
    assert_eq!(error, WriteError::Comment { block: 1 });
    assert_eq!(check_new(&there, &wanted), Err(error));
}

/// It is taken out and put in again, and is the same to the letter.
#[test]
fn a_moved_block_keeps_what_can_only_be_read() {
    let canvas = Element::new("canvas")
        .with_attribute("id", "c")
        .with_attribute("zoom", 2)
        .with_child(TextRun::new("x"));
    let comment = Element::new("textBlock")
        .with_attribute("id", "t")
        .with_child(commented("y", "t"));
    let others = ["1", "2", "3"].map(|id| node(id, id).into());
    let nodes = [canvas.clone().into(), comment.clone().into()];
    let mut page = page(nodes.into_iter().chain(others).collect());

    let mut wanted = read(&page.tree().unwrap());
    wanted.rotate_left(2);
    wanted[4].indent = zettel_api::Indent::try_from(1).unwrap();
    change(&mut page, &wanted);
    let children = page.tree().unwrap().children;
    assert_eq!(children[3], canvas.into());
    assert_eq!(children[4], comment.with_attribute("indent", 1).into());

    // The same without ids, as after reading Markdown.
    wanted.rotate_left(1);
    wanted[3].indent = zettel_api::Indent::MIN;
    let edits = replace(&page.tree().unwrap(), &without_ids(&wanted)).unwrap();
    make(&mut page, &edits);
    assert_eq!(read(&page.tree().unwrap()), wanted);
}

#[test]
fn an_id_that_a_merge_left_twice_is_not_touched() {
    let mut page = page(vec![
        node("a", "1").into(),
        node("a", "2").into(),
        node("b", "3").into(),
    ]);
    let mut wanted = read(&page.tree().unwrap());
    wanted[2].content = paragraph("new");
    assert_eq!(change(&mut page, &wanted).len(), 1);
}

/// The gap is not repaired as long as nothing about the indent changes.
#[test]
fn an_indent_is_set_only_if_it_would_show_differently() {
    let nodes = |second| {
        vec![
            node("a", "a").into(),
            node("b", "b").with_attribute("indent", second).into(),
        ]
    };
    let (a, b) = (block("a", 0, paragraph("a")), block("b", 1, paragraph("b")));
    let mut gap = page(nodes(5));
    assert_eq!(change(&mut gap, &[a.clone(), b.clone()]), []);
    // Below a deeper block the old indent would show as 2.
    let middle = block("m", 1, paragraph("m"));
    let edits = change(&mut gap, &[a.clone(), middle, b]);
    assert!(edits.contains(&set(1, "indent", 1)), "{edits:?}");

    let mut page = page(nodes(1));
    let edits = change(&mut page, &[a, block("b", 0, paragraph("b"))]);
    assert_eq!(edits, [set(1, "indent", AttrValue::Null)]);
}

#[test]
fn a_mention_keeps_its_id() {
    let mention = |id: Option<&str>| Inline::Mention {
        id: id.map(block_id),
        user_id: user_id(),
    };
    let line = |id, after: &str| BlockContent::Paragraph {
        text: vec![mention(id), text(after)],
    };
    let mut page = page(vec![
        Element::new("textBlock")
            .with_attribute("id", "a")
            .with_child(
                Element::new("mention")
                    .with_attribute("id", "m")
                    .with_attribute("userId", USER),
            )
            .with_child(TextRun::new("old"))
            .into(),
    ]);
    let edits = replace(&page.tree().unwrap(), &[block("a", 0, line(None, "new"))]).unwrap();
    make(&mut page, &edits);
    assert_eq!(
        read(&page.tree().unwrap()),
        [block("a", 0, line(Some("m"), "new"))]
    );
    // One that is given is taken.
    change(&mut page, &[block("a", 0, line(Some("n"), "new"))]);
}

#[test]
fn a_new_block_that_can_only_be_read_is_refused() {
    let page = three();
    let content = BlockContent::Unsupported {
        name: "canvas".to_owned(),
        text: String::new(),
    };
    let mut wanted = read(&page.tree().unwrap());
    wanted.push(block("d", 0, content));
    let error = replace(&page.tree().unwrap(), &wanted).unwrap_err();
    let name = "canvas".to_owned();
    assert_eq!(error, WriteError::Unsupported { block: 3, name });
    assert_eq!(check_new(&wanted[..3], &wanted), Err(error));
    // As long as it is on the page, it may stay there.
    assert_eq!(check_new(&wanted, &wanted), Ok(()));

    wanted[3].content = paragraph("fine");
    assert!(replace(&page.tree().unwrap(), &wanted).is_ok());
}

/// The page has such a block once. Whoever wants it twice wants a new one, wherever the second one is and
/// whatever id it has. And whoever gives its id to another block wants a new one as well: the block of the page
/// is the one with its id, or it goes.
#[test]
fn a_block_that_can_only_be_read_is_on_the_page_once() {
    let canvas_node = || {
        Element::new("canvas")
            .with_attribute("id", "c")
            .with_child(TextRun::new("x"))
    };
    let ends_with_it = page(vec![node("a", "a").into(), canvas_node().into()]);
    let page = page(vec![canvas_node().into(), node("a", "a").into()]);
    let there = read(&page.tree().unwrap());
    let (canvas, line) = (&there[0], &there[1]);
    let other = Block {
        id: Some(block_id("d")),
        ..canvas.clone()
    };
    let unnamed = Block {
        id: None,
        ..canvas.clone()
    };
    let renamed = Block {
        id: canvas.id.clone(),
        ..line.clone()
    };
    for (wanted, second) in [
        (vec![canvas.clone(), line.clone(), canvas.clone()], 2),
        (vec![canvas.clone(), line.clone(), other], 2),
        (vec![unnamed.clone(), canvas.clone(), line.clone()], 0),
        (vec![renamed.clone(), unnamed.clone()], 1),
        (vec![renamed, canvas.clone()], 1),
    ] {
        let error = replace(&page.tree().unwrap(), &wanted).unwrap_err();
        let name = "canvas".to_owned();
        assert_eq!(
            error,
            WriteError::Unsupported {
                block: second,
                name
            }
        );
        assert_eq!(check_new(&there, &wanted), Err(error), "{wanted:?}");
    }
    // A page that has it twice may keep both.
    let twice = [canvas.clone(), canvas.clone()];
    assert_eq!(check_new(&twice, &twice), Ok(()));
    // Which of two that read the same is the new one, the two can say differently: both refuse.
    let wanted = [unnamed.clone(), line.clone(), unnamed];
    let is_refused = |answer: Result<(), WriteError>| matches!(answer, Err(WriteError::Unsupported { name, .. }) if name == "canvas");
    let tree = ends_with_it.tree().unwrap();
    assert!(is_refused(replace(&tree, &wanted).map(drop)));
    assert!(is_refused(check_new(&read(&tree), &wanted)));
}

/// The engine makes no change next to such content but to replace everything.
#[test]
fn a_page_with_content_that_no_editor_writes_can_still_be_changed() {
    let current = |children: Vec<Node>| tree(children);
    let root = current(vec![Node::Foreign, node("a", "a").into()]);
    let same = [block("a", 0, paragraph("a"))];
    assert_eq!(replace(&root, &same).unwrap(), []);
    let wanted = [block("a", 0, paragraph("b"))];
    let edits = replace(&root, &wanted).unwrap();
    assert!(matches!(&edits[..], [Edit::ReplaceAll { .. }]), "{edits:?}");

    let inside = current(vec![node("a", "a").with_child(Node::Foreign).into()]);
    let edits = replace(&inside, &wanted).unwrap();
    assert!(
        matches!(&edits[..], [Edit::Replace { parent, .. }] if *parent == NodePath::ROOT),
        "{edits:?}"
    );
}

/// Each change costs as much time as the page is long. While they are made, nobody can type.
#[test]
fn many_changes_in_a_long_page_are_one() {
    let mut nodes: Vec<Node> = (0..8_000)
        .map(|n| node(&format!("b{n}"), "old").into())
        .collect();
    let kept = Element::new("textBlock").with_attribute("id", "b3");
    nodes[3] = kept.with_child(commented("same", "t")).into();
    let mut page = page(nodes.clone());

    let mut wanted = read(&page.tree().unwrap());
    for block in wanted.iter_mut().skip(2).step_by(2).take(3_900) {
        block.content = paragraph("new");
    }
    let edits = change(&mut page, &wanted);
    assert!(
        matches!(&edits[..], [Edit::Replace { range, .. }] if *range == (2..7_801)),
        "{} changes",
        edits.len()
    );
    // An id is a change too.
    wanted[7_900].id = Some(block_id("other"));
    for block in wanted.iter_mut().skip(2).step_by(2).take(3_900) {
        block.content = paragraph("newer");
    }
    let edits = change(&mut page, &wanted);
    assert!(matches!(&edits[..], [Edit::Replace { range, .. }] if *range == (2..7_901)));
    // What did not change is the same to the letter, even if it could not be written.
    assert_eq!(page.tree().unwrap().children[3], nodes[3]);
}

#[test]
fn text_outside_of_blocks_can_be_replaced() {
    let mut page = page(vec![
        node("a", "a").into(),
        TextRun::new("stray").into(),
        Element::new("pageBlock")
            .with_attribute("pageId", "none")
            .into(),
        Element::new("pageBlock")
            .with_attribute("pageId", PAGE)
            .into(),
    ]);
    let mut wanted = without_ids(&read(&page.tree().unwrap()));
    assert_eq!(wanted.len(), 3);
    wanted[1].indent = zettel_api::Indent::try_from(1).unwrap();
    let edits = replace(&page.tree().unwrap(), &wanted).unwrap();
    make(&mut page, &edits);
    assert_eq!(without_ids(&read(&page.tree().unwrap())), wanted);
    assert_eq!(through_a_document(&wanted).len(), 3);
}
