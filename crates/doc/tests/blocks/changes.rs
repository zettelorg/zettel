//! Only what is different is changed, so that others can type in the same block meanwhile.

use std::ops::Range;
use std::time::Instant;

use proptest::collection::vec;
use proptest::prelude::*;
use zettel_api::{
    Block, BlockColor, BlockContent, CellKind, Inline, Mark, TableCell, TableRow, ThreadId,
};
use zettel_doc::blocks::{read, replace};
use zettel_doc::engine::{
    Attributes, ClientId, DocEngine, Edit, Element, MarkName, Node, NodePath, OctoEngine, Stored,
    TextRun,
};
use zettel_doc::schema::engine_config;

use crate::generate::{any_page, words};
use crate::markdown_support::cell;
use crate::support::{
    USER, block, commented, link, make, marked, page, page_id, paragraph, text, text_block,
    user_id, without_ids,
};

/// Somebody who has the page open and types before they hear of any change by the server.
fn while_typing(page: &mut OctoEngine, at: impl Into<NodePath>, offset: usize, edits: &[Edit]) {
    let snapshot = page.encode_snapshot().unwrap();
    let stored = Stored {
        snapshot: Some(snapshot.as_bytes()),
        log: Vec::new(),
    };
    let writer = ClientId::random();
    let mut typist = OctoEngine::load(writer, &stored, engine_config()).unwrap();
    let typed = Edit::ReplaceText {
        text: at.into(),
        range: offset..offset,
        runs: vec![TextRun::new(" TYPED")],
    };
    let update = typist.edit(typist.revision(), &typed).unwrap().unwrap();
    make(page, edits);
    let _ = page.apply_update(&update, writer).unwrap();
}

fn contents(page: &OctoEngine) -> Vec<BlockContent> {
    let blocks = read(&page.tree().unwrap()).into_iter();
    blocks.map(|block| block.content).collect()
}

fn plan(page: &OctoEngine, wanted: &[BlockContent]) -> Vec<Edit> {
    let tree = page.tree().unwrap();
    let mut blocks = read(&tree);
    assert_eq!(blocks.len(), wanted.len());
    for (block, wanted) in blocks.iter_mut().zip(wanted) {
        block.content = wanted.clone();
    }
    replace(&tree, &blocks).unwrap()
}

fn line(inlines: &[Inline]) -> BlockContent {
    BlockContent::Paragraph {
        text: inlines.to_vec(),
    }
}

fn element(id: &str, children: Vec<Node>) -> Node {
    let element = Element::new("textBlock").with_attribute("id", id);
    Node::Element(Element {
        children,
        ..element
    })
}

fn node(name: &str) -> Node {
    let mention = Element::new(name).with_attribute("userId", USER);
    mention.with_attribute("id", "m").into()
}

/// The place and the length in UTF-16 units of each text that is replaced, and what comes in.
fn replaced(edits: &[Edit]) -> Vec<(Vec<usize>, Range<usize>, String)> {
    let replaced = |edit: &Edit| {
        let Edit::ReplaceText { text, range, runs } = edit else {
            panic!("{edit:?}");
        };
        let new = runs.iter().map(|run| run.text.as_str()).collect();
        (text.0.clone(), range.clone(), new)
    };
    edits.iter().map(replaced).collect()
}

#[test]
fn only_the_words_that_are_different_are_replaced() {
    let mut page = page(vec![
        text_block("a").into(),
        element(
            "b",
            vec![TextRun::new("💡 Ana saw the fox on Monday").into()],
        ),
    ]);
    let edits = plan(
        &page,
        &[paragraph("a"), paragraph("💡 Eva saw the fox on Friday")],
    );
    let wanted = [
        (vec![1, 0], 22..25, "Fri".to_owned()),
        (vec![1, 0], 3..5, "Ev".to_owned()),
    ];
    assert_eq!(replaced(&edits), wanted);
    while_typing(&mut page, [1, 0], 14, &edits);
    assert_eq!(
        contents(&page)[1],
        paragraph("💡 Eva saw the TYPED fox on Friday")
    );
}

#[test]
fn code_is_changed_word_by_word() {
    let code = |text: &str| BlockContent::Code {
        language: None,
        text: text.to_owned(),
    };
    let element = Element::new("codeBlock")
        .with_attribute("id", "a")
        .with_child(TextRun::new("let one = 1;\nlet two = 2;\n"));
    let mut page = page(vec![element.into()]);
    let edits = plan(&page, &[code("let one = 1;\nlet two = 3;\n")]);
    assert_eq!(replaced(&edits), [(vec![0, 0], 23..24, "3".to_owned())]);
    while_typing(&mut page, [0, 0], 7, &edits);
    assert_eq!(
        contents(&page),
        [code("let one TYPED = 1;\nlet two = 3;\n")]
    );
}

/// The text stays, and so does a mark that this version does not know.
#[test]
fn new_marks_do_not_touch_the_text() {
    let unknown = MarkName::plain("highlight");
    let bold = MarkName::plain("bold");
    let runs = vec![
        TextRun::new("one ").with_mark(unknown.clone(), Attributes::new()),
        TextRun::new("two").with_mark(bold, Attributes::new()),
        commented(" three", "t"),
    ];
    let mut page = page(vec![element("a", vec![Node::Text(runs)])]);
    let web = || link("https://example.org");
    let red = Mark::Color {
        text: Some(BlockColor::Rose),
        background: None,
    };
    let BlockContent::Paragraph { text: now } = &contents(&page)[0] else {
        panic!("no paragraph");
    };
    let mut comment = now[2].clone();
    if let Inline::Text { marks, .. } = &mut comment {
        marks.insert(0, web());
    }
    let wanted = line(&[
        marked("one ", &[Mark::Bold]),
        marked("two", &[red]),
        comment,
    ]);
    let edits = plan(&page, std::slice::from_ref(&wanted));
    let is_format = |edit: &Edit| matches!(edit, Edit::FormatText { .. });
    assert!(edits.len() == 3 && edits.iter().all(is_format), "{edits:?}");
    make(&mut page, &edits);
    assert_eq!(contents(&page), [wanted]);
    let shown = format!("{:?}", page.tree().unwrap());
    assert!(shown.contains("highlight"), "{shown}");
}

#[test]
fn a_new_break_or_mention_leaves_the_longer_side_alone() {
    let mention = || Inline::Mention {
        id: None,
        user_id: user_id(),
    };
    let after_break = |long: &str| vec![text(long), Inline::LineBreak, text("end")];
    let after_mention = |long: &str| vec![mention(), text(&format!(" {long}"))];
    let (long, typed) = ("a long text", "a TYPED long text");
    for (before, offset, wanted, after) in [
        ("a long text end", 1, after_break(long), after_break(typed)),
        (
            "Ana a long text",
            5,
            after_mention(long),
            after_mention(typed),
        ),
    ] {
        let mut page = page(vec![element("a", vec![TextRun::new(before).into()])]);
        let edits = plan(&page, &[line(&wanted)]);
        while_typing(&mut page, [0, 0], offset, &edits);
        let after = without_ids(&[Block::new(line(&after))]);
        assert_eq!(without_ids(&read(&page.tree().unwrap())), after);
    }
}

/// A line has a text before, between and after its breaks. Only the one that is different changes.
#[test]
fn lines_between_breaks_are_changed_one_by_one() {
    let texts = |lines: [&str; 4]| -> Vec<Inline> {
        let mut inlines = Vec::new();
        for (index, line) in lines.into_iter().enumerate() {
            if index > 0 {
                inlines.push(Inline::LineBreak);
            }
            if !line.is_empty() {
                inlines.push(text(line));
            }
        }
        inlines
    };
    let children = vec![
        TextRun::new("one").into(),
        Element::new("hardBreak").into(),
        TextRun::new("two").into(),
        Element::new("hardBreak").into(),
        Element::new("hardBreak").into(),
        TextRun::new("four").into(),
    ];
    let start = || page(vec![element("a", children.clone())]);

    let changed = start();
    let edits = plan(&changed, &[line(&texts(["one", "2", "", "four"]))]);
    assert_eq!(replaced(&edits), [(vec![0, 2], 0..3, "2".to_owned())]);

    // A text where there was none.
    let mut filled = start();
    let wanted = line(&texts(["one", "two", "three", "four"]));
    let edits = plan(&filled, std::slice::from_ref(&wanted));
    assert_eq!(edits.len(), 1, "{edits:?}");
    while_typing(&mut filled, [0, 5], 4, &edits);
    let wanted = line(&texts(["one", "two", "three", "four TYPED"]));
    assert_eq!(contents(&filled), [wanted]);

    // The second line goes, with one of the breaks around it, and not the lines below.
    let mut shorter = start();
    let inlines = vec![
        text("one"),
        Inline::LineBreak,
        Inline::LineBreak,
        text("four"),
    ];
    let edits = plan(&shorter, &[line(&inlines)]);
    while_typing(&mut shorter, [0, 5], 0, &edits);
    let wanted = vec![
        text("one"),
        Inline::LineBreak,
        Inline::LineBreak,
        text(" TYPEDfour"),
    ];
    assert_eq!(contents(&shorter), [line(&wanted)]);
}

/// All breaks are the same, so the lines next to them have to say which one goes.
#[test]
fn a_line_that_goes_does_not_shift_the_ones_below() {
    let with_breaks = |lines: &[&str]| {
        let mut nodes: Vec<Node> = Vec::new();
        for line in lines {
            nodes.push(TextRun::new(line).into());
            nodes.push(Element::new("hardBreak").into());
        }
        nodes.pop();
        nodes
    };
    let mut page = page(vec![element(
        "a",
        with_breaks(&["one", "two", "three", "four"]),
    )]);
    let wanted = |three| {
        let last = [Inline::LineBreak, text("four")];
        let mut inlines = vec![text("one"), Inline::LineBreak, text(three)];
        inlines.extend(last);
        line(&inlines)
    };
    let edits = plan(&page, &[wanted("three")]);
    while_typing(&mut page, [0, 4], 5, &edits);
    assert_eq!(contents(&page), [wanted("three TYPED")]);
}

/// What no editor writes is replaced, since it cannot be told which part of it is which.
#[test]
fn a_line_in_another_form_is_replaced() {
    let strange: [Vec<Node>; 3] = [
        vec![TextRun::new("a\nb").into()],
        vec![TextRun::new("a").into(), Element::new("emoji").into()],
        vec![
            TextRun::new("a").into(),
            node("mention"),
            Element::new("pageLink").into(),
        ],
    ];
    for children in strange {
        let mut page = page(vec![element("a", children)]);
        let edits = plan(&page, &[paragraph("new")]);
        assert!(matches!(&edits[..], [Edit::Replace { .. }]), "{edits:?}");
        make(&mut page, &edits);
        assert_eq!(contents(&page), [paragraph("new")]);
    }
}

fn data(line: &str) -> TableCell {
    cell(CellKind::Data, 1, 1, vec![text(line)])
}

fn table(rows: &[&[&str]]) -> BlockContent {
    let row = |cells: &&[&str]| TableRow {
        cells: cells.iter().map(|line| data(line)).collect(),
    };
    BlockContent::Table {
        rows: rows.iter().map(row).collect(),
    }
}

/// A table whose cells have a width, which blocks do not know.
fn wide_table(rows: &[&[&str]]) -> OctoEngine {
    let row = |cells: &&[&str]| {
        let cells = cells.iter().map(|line| {
            let cell = Element::new("tableCell").with_child(TextRun::new(line));
            Node::from(cell.with_attribute("colwidth", 120))
        });
        Node::Element(Element {
            children: cells.collect(),
            ..Element::new("tableRow")
        })
    };
    let table = Element {
        children: rows.iter().map(row).collect(),
        ..Element::new("table").with_attribute("id", "t")
    };
    page(vec![table.into()])
}

fn widths(page: &OctoEngine) -> usize {
    let tree = format!("{:?}", page.tree().unwrap());
    tree.matches("colwidth").count()
}

/// Text that somebody typed into another cell landed below the table when it was replaced as a whole.
#[test]
fn a_changed_cell_does_not_touch_another() {
    let mut page = wide_table(&[&["a", "b"], &["c", "d"]]);
    let edits = plan(&page, &[table(&[&["a", "b"], &["new", "d"]])]);
    assert_eq!(
        replaced(&edits),
        [(vec![0, 1, 0, 0], 0..1, "new".to_owned())]
    );
    while_typing(&mut page, [0, 0, 1, 0], 1, &edits);
    assert_eq!(
        contents(&page),
        [table(&[&["a", "b TYPED"], &["new", "d"]])]
    );
    assert_eq!(widths(&page), 4);
}

#[test]
fn rows_and_columns_come_and_go_beside_the_others() {
    let start: &[&[&str]] = &[&["a", "b"], &["c", "d"], &["e", "f"]];
    // Every row has the widths of its columns: a new one, one that moved, and one that did both.
    let cases: [(&[&[&str]], usize); 7] = [
        (&[&["a", "b"], &["new", "row"], &["c", "d"], &["e", "f"]], 8),
        (&[&["e", "f"], &["a", "b"], &["c", "d"]], 6),
        (&[&["e", "f!"], &["a", "b"], &["c", "d"]], 6),
        (&[&["a", "b"], &["e", "f"]], 4),
        (&[&["a", "b"], &["e", "f!"]], 4),
        (&[&["a", "x", "b"], &["c", "x", "d"], &["e", "x", "f"]], 6),
        (&[&["b"], &["d"], &["f"]], 3),
    ];
    for (rows, wide) in cases {
        let mut page = wide_table(start);
        let edits = plan(&page, &[table(rows)]);
        make(&mut page, &edits);
        assert_eq!(contents(&page), [table(rows)]);
        assert_eq!(widths(&page), wide, "{rows:?}");
    }
}

/// Blocks do not know the widths, so a table that is written anew has to get them from the old one.
#[test]
fn a_table_that_moves_keeps_its_widths() {
    let start = wide_table(&[&["a", "b"], &["c", "d"]]).tree().unwrap();
    let mut nodes = start.children;
    nodes.extend(["x", "y"].map(|id| element(id, vec![TextRun::new(id).into()])));
    let mut page = page(nodes);
    let mut wanted = read(&page.tree().unwrap());
    wanted.rotate_left(1);
    wanted[2].content = table(&[&["a", "b"], &["c", "new"]]);
    let edits = replace(&page.tree().unwrap(), &wanted).unwrap();
    make(&mut page, &edits);
    assert_eq!(read(&page.tree().unwrap()), wanted);
    assert_eq!(widths(&page), 4);
}

/// A cell belongs to its column, even if the one beside it says now what it said.
#[test]
fn cells_stay_in_their_columns() {
    let page = wide_table(&[&["a", "b"]]);
    let edits = plan(&page, &[table(&[&["b", "c"]])]);
    let wanted = [
        (vec![0, 0, 1, 0], 0..1, "c".to_owned()),
        (vec![0, 0, 0, 0], 0..1, "b".to_owned()),
    ];
    assert_eq!(replaced(&edits), wanted);
}

#[test]
fn a_changed_row_is_the_one_that_is_most_alike() {
    let page = wide_table(&[&["a", "b"], &["c", "d"]]);
    let edits = plan(&page, &[table(&[&["c", "x"]])]);
    let (first, rest) = edits.split_first().unwrap();
    let cell = NodePath::from([0, 1, 1, 0]);
    assert!(
        matches!(first, Edit::ReplaceText { text, .. } if *text == cell),
        "{edits:?}"
    );
    assert_eq!(rest.len(), 1, "{edits:?}");
}

#[test]
fn a_cell_becomes_another_kind_of_cell() {
    let mut page = wide_table(&[&["a", "b"]]);
    let row = TableRow {
        cells: vec![
            cell(CellKind::Header, 1, 1, vec![text("a")]),
            cell(CellKind::Data, 1, 2, vec![text("b")]),
        ],
    };
    let wanted = BlockContent::Table { rows: vec![row] };
    let edits = plan(&page, std::slice::from_ref(&wanted));
    make(&mut page, &edits);
    assert_eq!(contents(&page), [wanted]);
    assert_eq!(widths(&page), 2);
}

/// Each edit in a text costs time for all of it. One edit for all of them does not.
#[test]
fn many_changes_in_a_long_text_are_one() {
    let long = |word: &str| {
        let words = (0..30_000).map(|n| format!("word{n} {word} "));
        words.collect::<String>()
    };
    let blocks = [
        block("a", 0, paragraph("Ana met Bob in the park")),
        block("b", 0, paragraph(&format!("begin {}end", long("this")))),
        block("c", 0, paragraph("Ana met Bob in the park")),
    ];
    let mut page = page(zettel_doc::blocks::write(&blocks).unwrap());
    let short = "Eva met Bob in the wood";
    let new = format!("begin {}end", long("that"));
    let wanted = [paragraph(short), paragraph(&new), paragraph(short)];
    let start = Instant::now();
    let edits = plan(&page, &wanted);
    let places: Vec<_> = replaced(&edits)
        .into_iter()
        .map(|(place, _, _)| place[0])
        .collect();
    assert_eq!(places, [2, 2, 1, 0, 0]);
    while_typing(&mut page, [1, 0], 5, &edits);
    println!("{:?}", start.elapsed());
    let new = new.replacen("begin", "begin TYPED", 1);
    assert_eq!(
        contents(&page),
        [paragraph(short), paragraph(&new), paragraph(short)]
    );
}

/// The same for the cells of a long table and the lines of a long block.
#[test]
fn many_changes_in_many_places_of_a_block_are_one() {
    let table = |word: &str| {
        let row = |_| TableRow {
            cells: vec![data(word)],
        };
        BlockContent::Table {
            rows: (0..5_000).map(row).collect(),
        }
    };
    let lines = |word: &str| {
        let line = |_| [text(word), Inline::LineBreak];
        line_of((0..5_000).flat_map(line).collect())
    };
    for (before, after) in [(table("old"), table("new")), (lines("old"), lines("new"))] {
        let nodes = zettel_doc::blocks::write(&[block("a", 0, before)]).unwrap();
        let mut page = page(nodes);
        let edits = plan(&page, std::slice::from_ref(&after));
        assert_eq!(edits.len(), 1);
        make(&mut page, &edits);
        assert_eq!(contents(&page), [after]);
    }
}

fn line_of(text: Vec<Inline>) -> BlockContent {
    BlockContent::Paragraph { text }
}

/// Every piece of a text has all of its comments, so many of both are very many marks.
#[test]
fn many_comments_on_many_pieces_are_written_once() {
    let words = |word: &str| -> String { (0..5_000).map(|n| format!("w{n} {word} ")).collect() };
    let ids: Vec<_> = (0..2_000).map(|n| format!("t{n:04}")).collect();
    let mut run = TextRun::new(&words("this"));
    for id in &ids {
        run.marks.extend(commented("", id).marks);
    }
    let comment = |id: &String| Mark::Comment {
        thread_id: ThreadId::try_from(id.clone()).unwrap(),
    };
    let marks: Vec<_> = ids.iter().map(comment).collect();
    let wanted = line(&[marked(&words("that"), &marks)]);
    let page = page(vec![element("a", vec![run.into()])]);
    let edits = plan(&page, &[wanted]);
    let marks: usize = edits
        .iter()
        .map(|edit| format!("{edit:?}").matches("comment--").count())
        .sum();
    assert!(marks < 10_000, "{marks}");
}

/// A small change somewhere in a block, by the two numbers.
fn change(content: &mut BlockContent, what: u8, place: &prop::sample::Index, new: &str) {
    let lines: Vec<&mut Vec<Inline>> = match content {
        BlockContent::Paragraph { text }
        | BlockContent::Heading { text, .. }
        | BlockContent::Bulleted { text }
        | BlockContent::Numbered { text, .. }
        | BlockContent::Todo { text, .. }
        | BlockContent::Toggle { text }
        | BlockContent::Quote { text }
        | BlockContent::Callout { text, .. } => vec![text],
        BlockContent::Table { rows } => {
            if what == 0 && !rows.is_empty() {
                let row = rows[place.index(rows.len())].clone();
                rows.insert(place.index(rows.len()), row);
            } else if what == 1 && !rows.is_empty() {
                rows.remove(place.index(rows.len()));
            }
            rows.iter_mut()
                .flat_map(|row| &mut row.cells)
                .map(|cell| &mut cell.text)
                .collect()
        }
        BlockContent::Code { text, .. } => {
            let at = place.index(text.chars().count() + 1);
            let at = text.char_indices().nth(at).map_or(text.len(), |(at, _)| at);
            text.insert_str(at, new);
            return;
        }
        BlockContent::Divider
        | BlockContent::Image { .. }
        | BlockContent::File { .. }
        | BlockContent::PageLink { .. }
        | BlockContent::Unsupported { .. } => return,
    };
    let count = lines.len();
    let Some(line) = lines
        .into_iter()
        .nth(if count == 0 { 0 } else { place.index(count) })
    else {
        return;
    };
    let at = place.index(line.len() + 1);
    match (what, line.get_mut(at)) {
        (0, _) => line.insert(at, Inline::LineBreak),
        (1, Some(_)) => {
            line.remove(at);
        }
        (2, _) => line.insert(at, text(new)),
        (3, Some(Inline::Text { text, .. })) => text.push_str(new),
        (4, Some(Inline::Text { text, .. })) => *text = text.chars().skip(1).collect(),
        (5, Some(Inline::Text { marks, .. })) => marks.push(Mark::Strike),
        (6, Some(Inline::Text { marks, .. })) => marks.clear(),
        (_, _) => line.insert(at, Inline::PageLink { page_id: page_id() }),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2_000))]

    #[test]
    fn small_changes_make_the_wanted_page(
        nodes in any_page(),
        changes in vec((any::<prop::sample::Index>(), 0..8_u8, any::<prop::sample::Index>(), words()), 1..6),
    ) {
        let mut page = page(nodes);
        let tree = page.tree().unwrap();
        let mut wanted = read(&tree);
        if wanted.is_empty() {
            wanted.push(block("a", 0, paragraph("a")));
        }
        for (index, what, place, new) in &changes {
            let index = index.index(wanted.len());
            change(&mut wanted[index].content, *what, place, new);
        }
        let edits = replace(&tree, &wanted).unwrap();
        make(&mut page, &edits);
        let after = page.tree().unwrap();
        prop_assert_eq!(replace(&after, &wanted).unwrap(), vec![], "{:?}", edits);
        prop_assert_eq!(
            without_ids(&read(&after)),
            without_ids(&crate::generate::tidy(&wanted)),
            "{:?}", edits
        );
    }
}
