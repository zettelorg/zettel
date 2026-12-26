//! Changes inside a text, while others type in it.

use std::ops::Range;

use zettel_doc::engine::{
    AttrValue, Attributes, DocEngine, Edit, EditError, EditRefusal, Element, Mark, MarkName,
    MarkValue, Marks, Node, NodePath, Number, OctoEngine, TextRun,
};

use crate::crafted::{Bytes, ELEMENT, STRING, TYPE};
use crate::documents::{apply, block, empty, everything, insert, loaded};
use crate::fixtures::{Fixture, tree_json};
use crate::plain_text::PlainText as _;
use crate::yjs::{Partner, Recorded, Recording, exchange, texts_of};

fn bold(text: &str) -> TextRun {
    TextRun::new(text).with_mark(MarkName::plain("bold"), Attributes::new())
}

fn replace(text: impl Into<NodePath>, range: Range<usize>, runs: &[TextRun]) -> Edit {
    Edit::ReplaceText {
        text: text.into(),
        range,
        runs: runs.to_vec(),
    }
}

/// Puts marks on, or takes them off.
fn format(text: impl Into<NodePath>, range: Range<usize>, marks: &[(&str, bool)]) -> Edit {
    let value = |is_on: bool| is_on.then(|| MarkValue::Attributes(Attributes::new()));
    let mark = |(name, is_on): &(&str, bool)| (MarkName::plain(name), value(*is_on));
    Edit::FormatText {
        text: text.into(),
        range,
        marks: marks.iter().map(mark).collect(),
    }
}

/// A page of client 1,000 with these blocks.
fn page(blocks: Vec<Node>) -> OctoEngine {
    let mut engine = empty(1_000);
    insert(&mut engine, 0, blocks);
    engine
}

fn line(children: Vec<Node>) -> Node {
    Element {
        children,
        ..Element::new("textBlock")
    }
    .into()
}

fn edit(engine: &mut OctoEngine, edit: &Edit) -> Option<Vec<u8>> {
    engine.edit(engine.revision(), edit).unwrap()
}

fn refused(engine: &mut OctoEngine, edit: &Edit) -> EditRefusal {
    let before = everything(engine);
    let Err(EditError::Refused(refusal)) = engine.edit(engine.revision(), edit) else {
        panic!("expected a refusal");
    };
    assert_eq!(everything(engine), before);
    refusal
}

/// The runs of the text at a path.
fn runs(engine: &OctoEngine, path: &[usize]) -> Vec<TextRun> {
    let mut nodes = engine.tree().unwrap().children;
    let (last, parents) = path.split_last().unwrap();
    for index in parents {
        let Node::Element(element) = nodes.swap_remove(*index) else {
            panic!("an element");
        };
        nodes = element.children;
    }
    let Node::Text(runs) = nodes.swap_remove(*last) else {
        panic!("a text");
    };
    runs
}

#[test]
fn a_part_of_a_text_is_replaced_with_exactly_these_marks() {
    let text = || Node::Text(vec![bold("one two"), TextRun::new(" three")]);
    let check = |range: Range<usize>, new: &[TextRun], expected: &[TextRun]| {
        let mut engine = page(vec![line(vec![text()])]);
        let update = edit(&mut engine, &replace([0, 0], range, new));
        assert!(update.is_some());
        assert_eq!(runs(&engine, &[0, 0]), expected);
    };
    let plain = TextRun::new;
    // It does not take over the marks around it.
    check(4..7, &[plain("2")], &[bold("one "), plain("2 three")]);
    check(
        1..2,
        &[plain("N")],
        &[bold("o"), plain("N"), bold("e two"), plain(" three")],
    );
    check(
        4..7,
        &[bold("2"), plain("!")],
        &[bold("one 2"), plain("! three")],
    );
    check(5..9, &[], &[bold("one t"), plain("hree")]);
    check(0..13, &[plain("🔥")], &[plain("🔥")]);
    check(0..13, &[], &[]);
    // Nothing is deleted here.
    check(7..7, &[bold("s")], &[bold("one twos"), plain(" three")]);
    check(
        13..13,
        &[plain(""), plain(".")],
        &[bold("one two"), plain(" three.")],
    );
}

#[test]
fn marks_change_without_the_text() {
    let mut engine = page(vec![block("one two three").into()]);
    let before = everything(&engine);
    edit(
        &mut engine,
        &format([0, 0], 0..7, &[("bold", true), ("italic", true)]),
    )
    .unwrap();
    edit(
        &mut engine,
        &format([0, 0], 4..13, &[("bold", false), ("code", true)]),
    )
    .unwrap();
    let marked = |text: &str, names: &[&str]| {
        let value = || MarkValue::Attributes(Attributes::new());
        let marks: Marks = names
            .iter()
            .map(|name| (MarkName::plain(name), value()))
            .collect();
        let text = text.to_owned();
        TextRun { text, marks }
    };
    let expected = [
        marked("one ", &["bold", "italic"]),
        marked("two", &["code", "italic"]),
        marked(" three", &["code"]),
    ];
    assert_eq!(runs(&engine, &[0, 0]), expected);

    // Whoever types there at the same time writes in the same text.
    let mut late = loaded(Some(&before), &[]);
    let typed = late.edit(
        late.revision(),
        &replace([0, 0], 5..5, &[TextRun::new("X")]),
    );
    let _ = apply(&mut engine, &typed.unwrap().unwrap());
    assert_eq!(engine.tree().unwrap().plain_text(), "one tXwo three");
}

#[test]
fn an_edit_that_changes_nothing_is_no_update() {
    let mut engine = page(vec![line(vec![Node::Text(vec![
        bold("one"),
        TextRun::new(" two"),
    ])])]);
    for nothing in [
        replace([0, 0], 3..3, &[]),
        replace([0, 0], 3..3, &[TextRun::new("")]),
        replace([0, 0], 1..5, &[bold("n"), bold("e"), TextRun::new(" t")]),
        format([0, 0], 0..3, &[("bold", true)]),
        format([0, 0], 3..7, &[("bold", false)]),
        format([0, 0], 3..7, &[]),
    ] {
        let revision = engine.revision();
        assert_eq!(edit(&mut engine, &nothing), None, "{nothing:?}");
        assert_eq!(engine.revision(), revision);
    }
}

/// 2,000 comments on a text.
fn comments() -> Marks {
    let comment = |number| {
        let thread = format!("thread-{number}");
        let mark = Mark::overlapping("comment", &[("threadId", Some(&thread))]);
        (mark.name, MarkValue::Attributes(mark.attributes))
    };
    (0..2_000).map(comment).collect()
}

/// What an edit costs follows what differs between neighbouring runs, and not how many marks there
/// are on each of them.
#[test]
fn an_update_does_not_repeat_the_marks_for_each_run() {
    let comments = comments();
    let commented = |text: &str| TextRun {
        text: text.to_owned(),
        marks: comments.clone(),
    };
    let start = || {
        page(vec![line(vec![Node::Text(vec![commented(
            "one two three",
        )])])])
    };
    // A comment takes about 80 bytes where it begins and 40 where it ends.
    let all_comments = 2_000 * 120;
    let every_other_bold = |run: &dyn Fn(&str) -> TextRun| -> Vec<TextRun> {
        let bold_run = |text| {
            let run = run(text);
            run.with_mark(MarkName::plain("bold"), Attributes::new())
        };
        let runs = (0..1_000).map(|at| if at % 2 == 0 { run("a") } else { bold_run("b") });
        runs.collect()
    };

    for (runs, most) in [
        // They have the comments of the text around them, or none.
        (every_other_bold(&commented), 50_000),
        (every_other_bold(&TextRun::new), 50_000 + all_comments),
    ] {
        let mut engine = start();
        let update = edit(&mut engine, &replace([0, 0], 4..7, &runs)).unwrap();
        assert!(update.len() < most, "{} bytes", update.len());
        let found = self::runs(&engine, &[0, 0]);
        // The first "a" may have become one with what is before it.
        let last = found.len() - 1;
        assert_eq!(found[last - 999..last], runs[1..]);
        let len = found.iter().map(|run| run.text.len()).sum::<usize>();
        assert_eq!(len, "one  three".len() + 1_000);
    }
}

#[test]
fn marks_that_overlap_are_written_as_asked() {
    let run = |text: &str, names: &[&str]| {
        let value = || MarkValue::Attributes(Attributes::new());
        let marks = names.iter().map(|name| (MarkName::plain(name), value()));
        TextRun {
            text: text.to_owned(),
            marks: marks.collect(),
        }
    };
    let link = |text: &str, to: &str| {
        let to = Attributes::from([("href".to_owned(), to.into())]);
        run(text, &["bold"]).with_mark(MarkName::plain("link"), to)
    };
    let new = [
        run("a", &["bold"]),
        run("🔥", &["bold", "italic"]),
        run("c", &["bold", "code", "italic"]),
        run("d", &["bold", "code"]),
        link("e", "x"),
        link("f", "y"),
        run("g", &["bold"]),
    ];
    for around in [&[][..], &["italic"], &["bold", "strike"]] {
        for range in [0..0, 0..3, 1..2, 1..3, 3..3] {
            let mut engine = page(vec![line(vec![Node::Text(vec![run("123", around)])])]);
            edit(&mut engine, &replace([0, 0], range.clone(), &new)).unwrap();
            let mut expected = vec![run(&"123"[..range.start], around)];
            expected.extend(new.clone());
            expected.push(run(&"123"[range.end..], around));
            expected.retain(|run| !run.text.is_empty());
            assert_eq!(runs(&engine, &[0, 0]), expected, "{around:?} {range:?}");
        }
    }
}

/// A line with a break or a mention in it has several texts, and each has a place in the tree.
#[test]
fn the_path_says_which_text_of_a_line_is_meant() {
    let mention = || Node::from(Element::new("mention").with_attribute("id", "m"));
    let text = |text: &str| Node::from(TextRun::new(text));
    let row = |cell: Node| {
        Element::new("tableRow").with_child(Element::new("tableCell").with_child(cell))
    };
    let mut engine = page(vec![
        line(vec![
            text("one"),
            mention(),
            text("two"),
            mention(),
            mention(),
        ]),
        Element::new("table").with_child(row(text("cell"))).into(),
    ]);
    edit(&mut engine, &replace([0, 2], 0..3, &[TextRun::new("2")])).unwrap();
    edit(
        &mut engine,
        &replace([1, 0, 0, 0], 0..1, &[TextRun::new("b")]),
    )
    .unwrap();
    let texts = texts_of(&engine.tree().unwrap().children, &[]);
    let texts: Vec<_> = texts.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(texts, ["one", "2", "bell"]);

    for path in [vec![0], vec![0, 1], vec![0, 5], vec![]] {
        let edit = replace(NodePath(path.clone()), 0..0, &[TextRun::new("x")]);
        assert_eq!(
            refused(&mut engine, &edit),
            EditRefusal::NoSuchText,
            "{path:?}"
        );
    }
    for path in [[7, 0], [0, 1]] {
        let edit = format([path[0], path[1], 0], 0..1, &[("bold", true)]);
        let refusal = refused(&mut engine, &edit);
        let expected = if path[0] == 7 {
            EditRefusal::NoSuchElement
        } else {
            EditRefusal::NoSuchText
        };
        assert_eq!(refusal, expected);
    }
}

/// Two people who start typing in an empty line at the same time make a text each.
#[test]
fn a_range_can_go_over_several_texts_that_are_one_node() {
    let fixture = Fixture::load("two-texts");
    let load = || loaded(None, &[fixture.one("update").to_vec()]);
    let content =
        |engine: &OctoEngine| texts_of(&engine.tree().unwrap().children, &[])[0].1.clone();
    let before: Vec<char> = content(&load()).chars().collect();
    let len = before.len();
    assert!(len > 3);
    let string = |characters: &[char]| characters.iter().collect::<String>();
    let units = |text: &str| text.encode_utf16().count();
    for start in 0..=len {
        for end in start..=len {
            let mut engine = load();
            let range = units(&string(&before[..start]))..units(&string(&before[..end]));
            edit(&mut engine, &replace([0, 0], range, &[TextRun::new("NEW")])).unwrap();
            let expected = format!("{}NEW{}", string(&before[..start]), string(&before[end..]));
            assert_eq!(content(&engine), expected);
            if start < end {
                edit(
                    &mut engine,
                    &format([0, 0], 0..units(&expected), &[("bold", true)]),
                )
                .unwrap();
                assert_eq!(runs(&engine, &[0, 0]), [bold(&expected)]);
            }
        }
    }
}

#[test]
fn a_range_outside_a_text_or_inside_a_character_is_refused() {
    let mut engine = page(vec![block("a🔥b").into()]);
    let len = 4;
    for (range, refusal) in [
        (0..5, EditRefusal::TextOutOfRange { len }),
        (5..5, EditRefusal::TextOutOfRange { len }),
        (
            Range { start: 3, end: 1 },
            EditRefusal::TextOutOfRange { len },
        ),
        (0..2, EditRefusal::InsideCharacter { at: 2 }),
        (2..4, EditRefusal::InsideCharacter { at: 2 }),
        (2..2, EditRefusal::InsideCharacter { at: 2 }),
    ] {
        let edit = replace([0, 0], range.clone(), &[TextRun::new("x")]);
        assert_eq!(refused(&mut engine, &edit), refusal);
        let edit = format([0, 0], range, &[("bold", true)]);
        assert_eq!(refused(&mut engine, &edit), refusal);
    }
    let nowhere = format([0, 0], 1..1, &[("bold", true)]);
    assert_eq!(refused(&mut engine, &nowhere), EditRefusal::EmptyRange);
    let nameless = format([0, 0], 0..1, &[("", true)]);
    assert_eq!(refused(&mut engine, &nameless), EditRefusal::EmptyName);

    let half = Number::new(0.5).unwrap();
    let number = Attributes::from([("size".to_owned(), AttrValue::Number(half))]);
    let name = || MarkName::plain("size");
    let sized = TextRun::new("x").with_mark(name(), number.clone());
    let mark = Edit::FormatText {
        text: [0, 0].into(),
        range: 0..1,
        marks: [(name(), Some(MarkValue::Attributes(number)))].into(),
    };
    for edit in [replace([0, 0], 0..1, &[sized]), mark] {
        let expected = EditRefusal::NumberInMark("size".to_owned());
        assert_eq!(refused(&mut engine, &edit), expected);
    }

    // Offsets are those of a certain tree.
    let old = engine.revision();
    edit(&mut engine, &replace([0, 0], 0..1, &[])).unwrap();
    for edit in [
        replace([0, 0], 0..1, &[]),
        format([0, 0], 0..1, &[("bold", true)]),
    ] {
        let refused = engine.edit(old, &edit).unwrap_err();
        assert_eq!(refused, EditError::Refused(EditRefusal::Outdated));
    }
}

/// What somebody types while the server changes a text, and what both see in the end.
struct Case {
    /// Which text they type in, by a word in it, and where.
    typed: (&'static str, usize),
    edits: Vec<Edit>,
    text: &'static str,
}

fn case(typed: (&'static str, usize), edits: Vec<Edit>, text: &'static str) -> Case {
    Case { typed, edits, text }
}

/// Every case with somebody whose id is lower than the server's, and with one whose id is higher.
/// Yjs decides by that who comes first when two write in the same place.
fn play(partner: &mut impl Partner) {
    let mention = || Node::from(Element::new("mention").with_attribute("id", "m"));
    let new = || [TextRun::new("N"), bold("E"), TextRun::new("W")];
    let two = || vec![replace([0, 0], 4..7, &new())];
    // Overlapping parts are the business of whoever plans the edits, one after the other.
    let several = || {
        vec![
            replace([0, 0], 8..13, &[bold("3")]),
            replace([0, 0], 0..3, &new()),
        ]
    };
    let cases = [
        case(("one", 2), two(), "onXe NEW three"),
        case(("one", 4), two(), "one XNEW three"),
        case(("one", 6), two(), "one NEWX three"),
        case(("one", 7), two(), "one NEWX three"),
        case(("one", 9), two(), "one NEW tXhree"),
        // Next to the ends of the text.
        case(("one", 0), vec![replace([0, 0], 0..13, &new())], "XNEW"),
        case(("one", 8), vec![replace([0, 0], 0..13, &new())], "NEWX"),
        case(("one", 13), vec![replace([0, 0], 0..13, &new())], "NEWX"),
        case(("one", 13), vec![replace([0, 0], 8..13, &[])], "one two X"),
        case(("one", 10), vec![replace([0, 0], 8..13, &[])], "one two X"),
        // Two changes at once, and typing between them.
        case(("one", 5), several(), "NEW tXwo 3"),
        case(("one", 2), several(), "NEWX two 3"),
        case(("one", 13), several(), "NEW two 3X"),
        // Marks alone.
        case(
            ("one", 5),
            vec![format([0, 0], 4..7, &[("bold", true)])],
            "one tXwo three",
        ),
        // Behind a mention, and in a cell.
        case(("left", 5), vec![replace([1, 2], 0..5, &new())], "leftXNEW"),
        case(("left", 8), vec![replace([1, 2], 0..5, &new())], "leftNEWX"),
        case(
            ("cell", 2),
            vec![replace([2, 0, 0, 0], 2..4, &new())],
            "ceXNEW",
        ),
        case(
            ("cell", 2),
            vec![replace([2, 0, 1, 0], 0..5, &new())],
            "ceXll\nNEW",
        ),
    ];
    for (index, case) in cases.iter().enumerate() {
        for client in [2, 5_000] {
            let text = |text: &str| Node::from(TextRun::new(text));
            let cell = |content: &str| Element::new("tableCell").with_child(text(content));
            let row = Element::new("tableRow")
                .with_child(cell("cell"))
                .with_child(cell("other"));
            let mut engine = empty(1_000);
            let start = insert(
                &mut engine,
                0,
                vec![
                    block("one two three").into(),
                    line(vec![text("left"), mention(), text("right")]),
                    Element::new("table").with_child(row).into(),
                ],
            );
            partner.open(client);
            assert!(partner.receive(&start).is_empty());

            let (needle, offset) = case.typed;
            let theirs = partner.type_text(needle, offset, "X");
            let ours = case
                .edits
                .iter()
                .filter_map(|change| edit(&mut engine, change));
            let ours = ours.collect();
            exchange(&mut engine, partner, theirs, ours);
            let tree = engine.tree().unwrap();
            assert_eq!(tree_json(&tree), partner.tree(), "{index} {client}");
            let text = tree.plain_text();
            assert!(text.contains(case.text), "{index} {client}: {text}");
        }
    }
}

#[test]
fn typing_with_yjs_stays_where_it_was() {
    play(&mut Recorded::load("typing"));
}

#[test]
#[ignore = "needs Node: records the other side anew"]
fn record() {
    let mut recording = Recording::start(1);
    play(&mut recording);
    recording.write("typing");
}

/// Two servers never write in one page, but an old edit can meet a new one.
#[test]
fn two_changes_of_the_same_words_leave_both() {
    let start = everything(&page(vec![block("one two three").into()]));
    let mut all: Vec<_> = (0..3).map(|_| loaded(Some(&start), &[])).collect();
    let edits = [
        replace([0, 0], 4..7, &[TextRun::new("A")]),
        replace([0, 0], 2..9, &[bold("B")]),
        format([0, 0], 0..8, &[("bold", true)]),
    ];
    let updates: Vec<_> = all
        .iter_mut()
        .zip(&edits)
        .map(|(engine, change)| edit(engine, change).unwrap())
        .collect();
    for engine in &mut all {
        for update in &updates {
            let _ = apply(engine, update);
        }
    }
    let texts: Vec<_> = all
        .iter()
        .map(|engine| engine.tree().unwrap().plain_text())
        .collect();
    assert!(texts.iter().all(|text| *text == texts[0]), "{texts:?}");
    assert!(
        texts[0] == "onBAhree" || texts[0] == "onABhree",
        "{texts:?}"
    );
}

#[test]
fn a_text_with_something_else_in_it_is_left_alone() {
    // An element with a value among its children, which no path leads past.
    let update = Bytes::default().uints([1, 2, 1, 0]);
    let update = update.item(TYPE).in_root().uint(ELEMENT).text("textBlock");
    let update = update.item(STRING).in_item(1, 0).text("x").uint(0).0;
    let mut engine = loaded(None, &[update]);
    let edit = replace([0, 0], 0..0, &[TextRun::new("x")]);
    assert_eq!(refused(&mut engine, &edit), EditRefusal::ForeignContent);
}
