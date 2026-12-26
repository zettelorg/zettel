//! Changing a page through its Markdown.

use std::collections::BTreeMap;
use std::time::Instant;

use proptest::collection::vec;
use proptest::prelude::*;
use zettel_api::{
    Block, BlockColor, BlockContent, CellKind, HeadingLevel, ImageWidth, Inline, Mark,
    MarkdownLoss, TableCell, TableRow, TextExchange, ThreadId, TodoState,
};
use zettel_doc::blocks::{read, replace, write};
use zettel_doc::engine::{DocEngine, Edit, NodePath};
use zettel_doc::markdown::{
    Losses, Names, Rewrite, RewriteError, Rewritten, parse, render, rewrite,
};

use crate::generate::{any_markdown, any_page};
use crate::markdown_support::{
    bulleted, callout, cell, heading, line, names, numbered, one, page, todo,
};
use crate::support::{self, block, file_id, make, marked, page_id, paragraph, text, without_ids};

fn colored() -> Mark {
    Mark::Color {
        text: Some(BlockColor::Rose),
        background: None,
    }
}

fn comment(id: &str) -> Mark {
    let thread_id = ThreadId::try_from(id.to_owned()).unwrap();
    Mark::Comment { thread_id }
}

fn sentence(inlines: Vec<Inline>) -> BlockContent {
    BlockContent::Paragraph { text: inlines }
}

fn whole(current: &[Block], markdown: &str) -> Rewritten {
    rewrite(current, &Names::default(), Rewrite::Whole(markdown)).unwrap()
}

fn pieces(pieces: &[(&str, &str)]) -> Vec<TextExchange> {
    let piece = |(old, new): &(&str, &str)| TextExchange {
        old: (*old).to_owned(),
        new: (*new).to_owned(),
    };
    pieces.iter().map(piece).collect()
}

fn exchange(current: &[Block], of: &[(&str, &str)]) -> Result<Rewritten, RewriteError> {
    rewrite(current, &names(), Rewrite::Pieces(&pieces(of)))
}

#[track_caller]
fn assert_rewritten(rewritten: Rewritten, blocks: &[Block], lost: &[MarkdownLoss]) {
    assert_eq!(rewritten.blocks, blocks);
    assert_eq!(rewritten.lost, lost.iter().copied().collect::<Losses>());
}

/// The case it is all about: an AI corrects a word.
#[test]
fn a_corrected_word_leaves_the_rest_of_its_sentence_alone() {
    let with = |word: &str| {
        one(sentence(vec![
            text("The "),
            marked("quick", &[colored()]),
            text(&format!(" {word} fox ")),
            marked("jumps", &[Mark::Bold, comment("t")]),
        ]))
    };
    let rewritten = exchange(&with("brwon"), &[("brwon", "brown")]).unwrap();
    assert_rewritten(rewritten, &with("brown"), &[]);
}

#[test]
fn a_word_inside_a_colored_stretch_gets_its_color() {
    let all = |line: &str| one(sentence(vec![marked(line, &[colored(), comment("t")])]));
    let rewritten = exchange(&all("The quick fox"), &[("quick", "slow brown")]).unwrap();
    assert_rewritten(rewritten, &all("The slow brown fox"), &[]);
    // At the end nothing says that the color goes on.
    let rewritten = exchange(&all("The fox"), &[("The fox", "The fox runs")]).unwrap();
    let marks = [colored(), comment("t")];
    let wanted = one(sentence(vec![marked("The fox", &marks), text(" runs")]));
    assert_rewritten(rewritten, &wanted, &[]);
}

/// The colour stops before the word and begins again behind it.
#[test]
fn a_word_between_colored_ones_gets_no_color() {
    let red = |line: &str| marked(line, &[colored()]);
    let with = |word: &str| one(sentence(vec![red("one "), text(word), red(" three")]));
    let rewritten = exchange(&with("two"), &[("two", "2")]).unwrap();
    assert_rewritten(rewritten, &with("2"), &[]);
}

#[test]
fn a_replaced_word_loses_what_only_it_had() {
    let current = one(sentence(vec![
        text("a "),
        marked("red", &[colored()]),
        marked(" word", &[comment("t")]),
    ]));
    let rewritten = exchange(&current, &[("red", "blue")]).unwrap();
    let wanted = one(sentence(vec![
        text("a blue"),
        marked(" word", &[comment("t")]),
    ]));
    assert_rewritten(rewritten, &wanted, &[MarkdownLoss::Color]);
}

/// Blocks with a color, so that a new one can be told from an old one.
fn poem() -> Vec<Block> {
    let verse = |line: &str| sentence(vec![marked(line, &[colored()])]);
    page(
        ["one", "two", "three", "four"]
            .map(|line| (0, verse(line)))
            .into(),
    )
}

#[test]
fn blocks_are_inserted_deleted_and_moved() {
    let poem = poem();
    let new = |line: &str| Block::new(paragraph(line));
    let [a, b, c, d] = <[Block; 4]>::try_from(poem.clone()).unwrap();

    let rewritten = whole(&poem, "one\n\nnew\n\ntwo\n\nthree\n\nfour\n");
    let wanted = [a.clone(), new("new"), b.clone(), c.clone(), d.clone()];
    assert_rewritten(rewritten, &wanted, &[]);

    let rewritten = whole(&poem, "one\n\nthree\n\nfour\n");
    assert_rewritten(
        rewritten,
        &[a.clone(), c.clone(), d.clone()],
        &[MarkdownLoss::Color],
    );

    let rewritten = whole(&poem, "two\n\nthree\n\nfour\n\none\n");
    assert_rewritten(
        rewritten,
        &[b.clone(), c.clone(), d.clone(), a.clone()],
        &[],
    );

    // The one that was corrected is found although the one above is gone.
    let rewritten = whole(&poem, "one\n\nthrees\n\nfour\n");
    let mut changed = c;
    changed.content = sentence(vec![marked("three", &[colored()]), text("s")]);
    assert_rewritten(rewritten, &[a, changed, d], &[MarkdownLoss::Color]);
}

#[test]
fn a_block_is_split_and_joined() {
    let current = page(vec![
        (0, sentence(vec![marked("one", &[colored()]), text(" two")])),
        (0, paragraph("three")),
    ]);
    let split = whole(&current, "one\n\ntwo\n\nthree\n");
    let mut first = current[0].clone();
    first.content = sentence(vec![marked("one", &[colored()])]);
    let wanted = [first, Block::new(paragraph("two")), current[1].clone()];
    assert_rewritten(split, &wanted, &[]);

    let joined = whole(&current, "one two three\n");
    let mut first = current[0].clone();
    first.content = sentence(vec![marked("one", &[colored()]), text(" two three")]);
    assert_rewritten(joined, &[first], &[]);
}

#[test]
fn equal_blocks_stay_apart() {
    let same = || sentence(vec![marked("same", &[comment("t")])]);
    let current = page(vec![
        (0, same()),
        (0, paragraph("same")),
        (0, paragraph("end")),
    ]);
    let rewritten = whole(&current, "same\n\nsome\n\nend\n");
    let mut wanted = current.clone();
    wanted[1].content = paragraph("some");
    assert_rewritten(rewritten, &wanted, &[]);

    let rewritten = whole(&current, "same\n\nsame\n\nsame\n\nend\n");
    let ids: Vec<_> = rewritten.blocks.iter().map(|block| &block.id).collect();
    assert_eq!(ids.iter().filter(|id| id.is_none()).count(), 1);
    assert_eq!(rewritten.lost, Losses::new());
}

#[test]
fn what_a_block_is_changes_in_place() {
    let current = page(vec![
        (0, sentence(vec![marked("a", &[colored()])])),
        (0, todo(TodoState::Open, "b")),
        (0, callout(BlockColor::Grey, None, "c")),
        (0, numbered(Some(3), "d")),
        (0, numbered(None, "e")),
    ]);
    let markdown = "## a\n\n- [x] b\n\n> [!NOTE]\n> cc\n\n1. d\n2. e\n";
    let mut wanted = current.clone();
    wanted[0].content = BlockContent::Heading {
        level: HeadingLevel::Two,
        text: vec![marked("a", &[colored()])],
    };
    wanted[1].content = todo(TodoState::Done, "b");
    // Markdown shows a grey one as a blue one.
    wanted[2].content = callout(BlockColor::Grey, None, "cc");
    wanted[3].content = numbered(None, "d");
    assert_rewritten(whole(&current, markdown), &wanted, &[]);

    wanted[2].content = callout(BlockColor::Green, None, "c");
    let markdown = markdown.replace("[!NOTE]\n> cc", "[!TIP]\n> c");
    assert_rewritten(whole(&current, &markdown), &wanted, &[]);
}

/// What Markdown cannot show is still where it was.
#[test]
fn a_page_with_content_that_markdown_cannot_express() {
    let image = |alt: &str| BlockContent::Image {
        file_id: Some(file_id()),
        alt: alt.to_owned(),
        width: Some(ImageWidth::try_from(50).unwrap()),
    };
    let unknown = |text: &str| BlockContent::Unsupported {
        name: "canvas".to_owned(),
        text: text.to_owned(),
    };
    let current = page(vec![
        (0, paragraph("a")),
        (1, paragraph("inside")),
        (0, unknown("")),
        (0, unknown("drawing")),
        (0, image("old")),
        (0, BlockContent::Table { rows: Vec::new() }),
        (0, paragraph("last")),
    ]);
    let rewritten = exchange(&current, &[("last", "end"), ("![old]", "![new]")]).unwrap();
    let mut wanted = current.clone();
    wanted[4].content = image("new");
    wanted[6].content = paragraph("end");
    assert_rewritten(rewritten, &wanted, &[]);

    // What it says can be changed, but then it is a paragraph.
    let rewritten = exchange(&current, &[("drawing", "text")]).unwrap();
    let mut wanted = current.clone();
    wanted[3] = Block::new(paragraph("text"));
    assert_rewritten(rewritten, &wanted, &[MarkdownLoss::UnknownBlock]);

    let other = "zettel:file/00000000-0000-0000-0000-000000000009";
    let own = format!("zettel:file/{}", file_id().0);
    let rewritten = exchange(&current, &[(&own, other)]).unwrap();
    assert_eq!(rewritten.lost, [MarkdownLoss::ImageWidth].into());
}

/// A block that is not under the same parent any more gets another indent, and no other does.
#[test]
fn indents_follow_the_markdown() {
    let current = page(vec![
        (0, paragraph("a")),
        (1, paragraph("b")),
        (0, bulleted("c")),
        (1, bulleted("d")),
        (0, bulleted("e")),
    ]);
    // Now `b` would be inside of the new item.
    let rewritten = whole(&current, "a\n\n- new\n\nb\n\n- c\n  - d\n    - e\n");
    let indents: Vec<_> = rewritten
        .blocks
        .iter()
        .map(|block| block.indent.get())
        .collect();
    assert_eq!(indents, [0, 0, 0, 0, 1, 2]);
    let ids: Vec<_> = current.iter().map(|block| block.id.clone()).collect();
    let mut kept: Vec<_> = rewritten.blocks.into_iter().map(|block| block.id).collect();
    assert_eq!(kept.remove(1), None);
    assert_eq!(kept, ids);
}

fn grid(rows: &[&[(&str, bool)]]) -> BlockContent {
    let row = |(index, cells): (usize, &&[(&str, bool)])| {
        let kind = if index == 0 {
            CellKind::Header
        } else {
            CellKind::Data
        };
        let cell = |(line, is_colored): &(&str, bool)| {
            let marks: &[Mark] = if *is_colored { &[colored()] } else { &[] };
            cell(kind, 1, 1, vec![marked(line, marks)])
        };
        TableRow {
            cells: cells.iter().map(cell).collect(),
        }
    };
    BlockContent::Table {
        rows: rows.iter().enumerate().map(row).collect(),
    }
}

#[test]
fn a_table_is_changed_cell_by_cell() {
    let current = one(grid(&[
        &[("a", true), ("b", false)],
        &[("c", true), ("d", true)],
    ]));
    let table = |rows: &[&[(&str, bool)]]| one(grid(rows));

    let rewritten = exchange(&current, &[("| b |", "| bb |")]).unwrap();
    let wanted = table(&[&[("a", true), ("bb", false)], &[("c", true), ("d", true)]]);
    assert_rewritten(rewritten, &wanted, &[]);

    // A new row, and then a new column.
    let rewritten = whole(&current, "| a | b |\n|-|-|\n| x | y |\n| c | d |\n");
    let wanted = table(&[
        &[("a", true), ("b", false)],
        &[("x", false), ("y", false)],
        &[("c", true), ("d", true)],
    ]);
    assert_rewritten(rewritten, &wanted, &[]);
    let rewritten = whole(&current, "| a | b | x |\n|-|-|-|\n| c | d | y |\n");
    let wanted = table(&[
        &[("a", true), ("b", false), ("x", false)],
        &[("c", true), ("d", true), ("y", false)],
    ]);
    assert_rewritten(rewritten, &wanted, &[]);

    // One goes and another comes.
    let three = one(grid(&[&[("a", false)], &[("b", true)], &[("c", true)]]));
    let rewritten = whole(&three, "| a |\n|-|\n| c |\n| x |\n");
    let wanted = one(grid(&[&[("a", false)], &[("c", true)], &[("x", false)]]));
    assert_rewritten(rewritten, &wanted, &[MarkdownLoss::Color]);

    // Headers at the side stay there.
    let side = |rows: &[[&str; 2]]| {
        let row = |[a, b]: &[&str; 2]| TableRow {
            cells: vec![
                cell(CellKind::Header, 1, 1, vec![text(a)]),
                cell(CellKind::Data, 1, 1, vec![text(b)]),
            ],
        };
        let rows = rows.iter().map(row).collect();
        one(BlockContent::Table { rows })
    };
    let markdown = "| a | b |\n|-|-|\n| c | d |\n| x | y |\n";
    let rewritten = whole(&side(&[["a", "b"], ["c", "d"]]), markdown);
    let BlockContent::Table { rows } = &rewritten.blocks[0].content else {
        panic!("no table");
    };
    assert_eq!(rows[..2], {
        let wanted = side(&[["a", "b"], ["c", "d"]]);
        let BlockContent::Table { rows } = wanted[0].content.clone() else {
            panic!("no table");
        };
        rows
    });

    // A row that is shorter than the others, which only we allow.
    let rewritten = whole(&current, "| a |\n|-|\n| c | d |\n");
    assert_eq!(rewritten.lost, Losses::new());
    let rewritten = whole(&current, "| a | b |\n|-|-|\n| c |\n");
    assert_eq!(rewritten.lost, [MarkdownLoss::Color].into());

    // A row less.
    let rewritten = whole(&current, "| a | b |\n|-|-|\n");
    let wanted = table(&[&[("a", true), ("b", false)]]);
    assert_rewritten(rewritten, &wanted, &[MarkdownLoss::Color]);
}

#[test]
fn merged_cells_stay_merged() {
    let data = |columns, rows, line: &str| cell(CellKind::Data, columns, rows, vec![text(line)]);
    let merged = |last: &str| {
        let rows: [Vec<TableCell>; 2] = [
            vec![data(1, 2, "a"), data(2, 1, "b")],
            vec![data(1, 1, "c"), data(1, 1, last)],
        ];
        one(BlockContent::Table {
            rows: rows.map(|cells| TableRow { cells }).into(),
        })
    };
    let rewritten = exchange(&merged("d"), &[("| d |", "| dd |")]).unwrap();
    assert_rewritten(rewritten, &merged("dd"), &[]);
    // Something new in a cell that is part of another.
    let rewritten = exchange(&merged("d"), &[("| b | |", "| b | x |")]).unwrap();
    assert_eq!(rewritten.lost, [MarkdownLoss::TableLayout].into());
    let BlockContent::Table { rows } = &rewritten.blocks[0].content else {
        panic!("no table");
    };
    assert!(rows.iter().all(|row| row.cells.len() == 3));
    assert_eq!(rewritten.blocks[0].id, merged("d")[0].id);
}

#[test]
fn a_piece_occurs_exactly_once() {
    let current = page(vec![
        (0, paragraph("one two")),
        (0, paragraph("two ababa")),
        (0, bulleted("three")),
    ]);
    let failed = |of: &[(&str, &str)]| exchange(&current, of).unwrap_err();
    let not_once = |piece, found| RewriteError::NotOnce { piece, found };
    assert_eq!(failed(&[("two", "2")]), not_once(1, 2));
    assert_eq!(failed(&[("one", "1"), ("four", "4")]), not_once(2, 0));
    assert_eq!(failed(&[("aba", "x")]), not_once(1, 2));
    assert!(matches!(
        failed(&[("", "x")]),
        RewriteError::NotOnce { piece: 1, .. }
    ));
    assert_eq!(
        failed(&[("three", "3"), ("one two", "x"), ("two\n\ntwo", "y")]),
        RewriteError::Overlap { piece: 2, other: 3 }
    );
    let error = failed(&[("one", "1"), ("four", "4")]).to_string();
    assert_eq!(
        error,
        "piece 2 occurs 0 times in the page, it has to occur exactly once"
    );

    // Over two blocks, next to another, and none is looked up in what another one brought.
    let rewritten = exchange(
        &current,
        &[
            ("ababa", "one two"),
            ("one two\n\ntwo", "ababa"),
            ("- three", "4"),
        ],
    );
    let contents: Vec<_> = rewritten
        .unwrap()
        .blocks
        .into_iter()
        .map(|block| block.content)
        .collect();
    assert_eq!(contents, [paragraph("ababa one two"), paragraph("4")]);
}

/// Another reader sees other titles, and what a reader sees is never written into a page.
#[test]
fn titles_do_not_matter() {
    let current = line(vec![
        marked("a ", &[colored()]),
        Inline::PageLink { page_id: page_id() },
        text(" b"),
    ]);
    let seen = render(&current, &names()).unwrap().markdown;
    assert!(seen.contains("Trip"));
    assert_rewritten(whole(&current, &seen), &current, &[]);
    let renamed = seen.replace("Trip", "Journey").replace(" b", " c");
    let wanted = line(vec![
        marked("a ", &[colored()]),
        Inline::PageLink { page_id: page_id() },
        text(" c"),
    ]);
    assert_rewritten(whole(&current, &renamed), &wanted, &[]);
}

/// What the new Markdown says and no page can hold is told, as when it is read.
#[test]
fn losses_of_the_new_markdown_are_told() {
    let current = one(paragraph("a"));
    let rewritten = whole(&current, "a\n\n#### b\n\n[c](notes.md)\n");
    let lost = [MarkdownLoss::HeadingLevel, MarkdownLoss::Address];
    assert_eq!(rewritten.lost, lost.into());
    assert_eq!(
        rewritten.blocks[1].content,
        heading(HeadingLevel::Three, "b")
    );
    assert!(matches!(
        rewrite(
            &current,
            &names(),
            Rewrite::Whole(&"a".repeat((8 << 20) + 1))
        ),
        Err(RewriteError::Parse(_))
    ));
}

/// How much of each thing that Markdown cannot say there is.
fn extras(blocks: &[Block]) -> BTreeMap<MarkdownLoss, usize> {
    let mut extras = BTreeMap::new();
    let mut add = |loss, amount| *extras.entry(loss).or_default() += amount;
    for block in blocks {
        let mut lines: Vec<&[Inline]> = Vec::new();
        lines.extend(block.content.as_line().map(|(_, line)| line));
        if let BlockContent::Table { rows } = &block.content {
            let cells = rows.iter().flat_map(|row| &row.cells);
            lines.extend(cells.map(|cell| cell.text.as_slice()));
        }
        if matches!(block.content, BlockContent::Unsupported { .. }) {
            add(MarkdownLoss::UnknownBlock, 1);
        }
        if matches!(block.content, BlockContent::Image { width: Some(_), .. }) {
            add(MarkdownLoss::ImageWidth, 1);
        }
        for inline in lines.into_iter().flatten() {
            let Inline::Text { text, marks } = inline else {
                continue;
            };
            for mark in marks {
                if matches!(mark, Mark::Color { .. }) {
                    add(MarkdownLoss::Color, text.chars().count());
                } else if matches!(mark, Mark::Comment { .. }) {
                    add(MarkdownLoss::Comment, text.chars().count());
                }
            }
        }
    }
    extras
}

/// Lines of Markdown changed at random, as a careless program might.
fn changed(markdown: &str, changes: &[(u8, prop::sample::Index, String)]) -> String {
    let mut lines: Vec<String> = markdown.lines().map(str::to_owned).collect();
    for (what, place, new) in changes {
        let place = place.index(lines.len() + 1);
        if place == lines.len() {
            lines.push(new.clone());
            continue;
        }
        match what {
            0 => {
                lines.remove(place);
            }
            1 => lines.insert(place, lines[place].clone()),
            2 => lines.insert(place, new.clone()),
            3 => lines[place].push_str(new),
            4 => {
                let line = lines.remove(place);
                lines.insert(place / 2, line);
            }
            _ => {
                let last = lines[place].pop();
                lines[place].insert_str(0, if last.is_some() { "x" } else { "" });
            }
        }
    }
    lines.join("\n")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1_000))]

    #[test]
    fn an_unchanged_page_gets_no_edit_at_all(nodes in any_page()) {
        let tree = support::page(nodes).tree().unwrap();
        let blocks = read(&tree);
        let rendered = render(&blocks, &names()).unwrap();
        let rewritten = whole(&blocks, &rendered.markdown);
        prop_assert_eq!(rewritten.lost, Losses::new());
        prop_assert_eq!(replace(&tree, &rewritten.blocks).unwrap(), vec![]);
        prop_assert_eq!(rewritten.blocks, blocks);
    }

    #[test]
    fn one_word_touches_one_block(nodes in any_page(), place in any::<prop::sample::Index>()) {
        let word = support::block("u", 0, sentence(vec![
            marked("some", &[colored()]), text(" unique word"),
        ]));
        let place = place.index(nodes.len() + 1);
        let mut nodes = nodes;
        nodes.splice(place..place, write(&[word]).unwrap());
        let mut page = support::page(nodes);
        let tree = page.tree().unwrap();
        let blocks = read(&tree);
        let rewritten = exchange(&blocks, &[("unique", "single")]).unwrap();
        prop_assert_eq!(rewritten.lost, Losses::new());
        let edits = replace(&tree, &rewritten.blocks).unwrap();
        prop_assert_eq!(edits.len(), 1, "{:?}", edits);
        let is_there = matches!(&edits[0], Edit::Replace { parent, .. } if *parent == NodePath::from([place]));
        prop_assert!(is_there, "{:?}", edits);
        make(&mut page, &edits);
        let after = read(&page.tree().unwrap());
        prop_assert_eq!(without_ids(&after), without_ids(&rewritten.blocks));
    }

    #[test]
    fn the_result_is_what_was_sent(
        nodes in any_page(),
        changes in vec((0..6_u8, any::<prop::sample::Index>(), any_markdown()), 0..4),
    ) {
        let mut page = support::page(nodes);
        let tree = page.tree().unwrap();
        let blocks = read(&tree);
        let changes: Vec<_> = changes
            .into_iter()
            .map(|(what, place, (new, _))| (what, place, new))
            .collect();
        let markdown = changed(&render(&blocks, &names()).unwrap().markdown, &changes);
        let rewritten = whole(&blocks, &markdown);
        let normal = |blocks: &[Block]| {
            let markdown = render(blocks, &names()).unwrap().markdown;
            parse(&markdown).unwrap().blocks
        };
        let sent = parse(&markdown).unwrap().blocks;
        prop_assert_eq!(normal(&rewritten.blocks), normal(&sent), "\n{}", markdown);

        // Whatever is gone is told.
        for (loss, before) in extras(&blocks) {
            let after = extras(&rewritten.blocks).get(&loss).copied().unwrap_or(0);
            prop_assert!(after >= before || rewritten.lost.contains(&loss), "{:?}", loss);
        }

        let edits = replace(&tree, &rewritten.blocks).unwrap();
        make(&mut page, &edits);
        prop_assert_eq!(
            without_ids(&read(&page.tree().unwrap())),
            without_ids(&rewritten.blocks)
        );
    }
}

/// Every block of a long page is changed a little, which leaves no two the same.
#[test]
fn a_long_page_is_compared_in_time() {
    let line = |n: usize, word: &str| format!("Line {n} of a long page says {word} and goes on");
    let page = |word: &str| -> Vec<Block> {
        let block = |n| block(&format!("b{n}"), 0, paragraph(&line(n, word)));
        (0..5_000).map(block).collect()
    };
    let current = page("this");
    let markdown = render(&page("that"), &names()).unwrap().markdown;
    let start = Instant::now();
    let rewritten = whole(&current, &markdown);
    println!("{:?}", start.elapsed());
    assert_eq!(rewritten.blocks, page("that"));
}
