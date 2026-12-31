//! Markdown that is made to cost much. Every one of these would take minutes or gigabytes if the
//! work grew with the square of its size, and the test runner stops a test after a minute.

use std::fmt::Write as _;
use std::time::Instant;

use zettel_api::{
    Block, BlockContent, CellKind, CellSpan, Inline, LongLines, Mark, MarkdownLoss, TableCell,
    TableRow, WIRE_LIMITS,
};
use zettel_doc::blocks::{COMMENT_RANGE, read, replace};
use zettel_doc::engine::{DocEngine, Edit, Element, Node, TextRun};
use zettel_doc::markdown::{
    Names, ParseError, RenderError, Rewrite, render, rewrite, weigh_markdown,
};

use crate::markdown_support::parse;
use crate::support::{block, commented, make, marked, page, text};

const MIB: usize = 1 << 20;

/// `unit` as often as it fits into `bytes`.
fn filled(unit: &str, bytes: usize) -> String {
    unit.repeat(bytes / unit.len())
}

fn hostile() -> Vec<(&'static str, String)> {
    let half = MIB / 2;
    let long_address = format!("https://example.org/{}", "a".repeat(2_000));
    let marks = filled("a*b*", half);
    vec![
        ("nested quotes", ">".repeat(10_000) + " a"),
        (
            "quotes in every line",
            filled(&(">".repeat(500) + "a\n"), half),
        ),
        (
            "nested lists",
            (0..2_000).fold(String::new(), |all, n| all + &" ".repeat(2 * n) + "- a\n"),
        ),
        ("one long line", "a ".repeat(5 * MIB / 2)),
        (
            "an unclosed fence",
            "```\n".to_owned() + &filled("a\n", half),
        ),
        ("open brackets", filled("[", half)),
        ("open images", filled("![", half)),
        (
            "nested images",
            filled("![", half / 4) + "a" + &filled("](b)", half / 4),
        ),
        ("open marks", filled("*a _b ", half)),
        (
            "open code",
            (1..700).fold(String::new(), |all, n| all + &"`".repeat(n) + " "),
        ),
        ("open tags", filled("<u>", half)),
        ("open comments", filled("<!-- a ", half)),
        ("open toggles", filled("<details><summary>\n", half)),
        ("toggles", filled("<details><summary>a</summary>\n", half)),
        ("entities", filled("&#32;", half)),
        (
            "a link over many marks",
            format!("[{marks}]({long_address})"),
        ),
        (
            "one address for many links",
            format!("[a]: {long_address}\n\n{}", filled("[a] ", half)),
        ),
        (
            "a wide table",
            format!(
                "|{0}\n|{1}\n{2}",
                filled("a|", 9_000),
                filled("-|", 9_000),
                filled("|\n", half)
            ),
        ),
        (
            "wide rows",
            format!(
                "|a|\n|-|\n{}",
                filled(&(filled("a|", 2_000) + "\n"), 40_000)
            ),
        ),
        (
            "definitions",
            (0..20_000).fold(String::new(), |mut all, n| {
                writeln!(all, "[{n}]: a").unwrap();
                all
            }),
        ),
    ]
}

#[test]
fn the_work_grows_with_the_length() {
    let max = WIRE_LIMITS.page_blocks;
    for (what, markdown) in hostile() {
        let start = Instant::now();
        let parsed = match parse(&markdown) {
            Ok(parsed) => parsed,
            Err(error) => {
                assert_eq!(error, ParseError::TooManyBlocks { max }, "{what}");
                continue;
            }
        };
        let rendered = render(&parsed.blocks, &Names::default());
        println!("{what}: {} bytes, {:?}", markdown.len(), start.elapsed());
        if let Err(error) = rendered {
            assert_eq!(error, RenderError::TooLong { max: 64 * MIB }, "{what}");
        }
    }
}

#[test]
fn a_long_address_is_repeated_only_so_often() {
    let address = format!("https://example.org/{}", "a".repeat(2_000));
    let markdown = format!("[{}]({address})", filled("a*b*", 2 * MIB));
    let parsed = parse(&markdown).unwrap();
    assert_eq!(parsed.lost, [MarkdownLoss::Address].into());
    let bytes = serde_json::to_string(&parsed.blocks).unwrap().len();
    assert!(bytes < 120 * MIB, "{bytes}");
}

/// Each of the many new pieces inside of a text with as many comments as it can have would get all of them.
#[test]
fn comments_are_repeated_only_so_often() {
    let most = COMMENT_RANGE.overlap;
    let thread = |n| crate::support::thread(&format!("t{n:04}"));
    let marks: Vec<_> = (0..most)
        .map(|n| Mark::Comment {
            thread_id: thread(n),
        })
        .collect();
    let content = BlockContent::Paragraph {
        text: vec![marked("one two", &marks)],
    };
    let current = [block("a", 0, content)];
    let run = commented("one two", "t0000");
    let run = (1..most).fold(run, |mut run, n| {
        run.marks.extend(commented("", &format!("t{n:04}")).marks);
        run
    });
    let element = Element::new("textBlock").with_attribute("id", "a");
    let mut page = page(vec![element.with_child(run).into()]);
    assert_eq!(read(&page.tree().unwrap()), current);
    let markdown = format!("one {} two", filled("a*b*", 30_000));
    let wanted = Rewrite::Whole(&markdown);
    let rewritten = rewrite(&current, &Names::default(), wanted).unwrap();
    assert_eq!(rewritten.lost, [MarkdownLoss::Comment].into());
    let marks = marks_in(&rewritten.blocks);
    assert!((2 * most..200_000).contains(&marks), "{marks}");

    let edits = replace(&page.tree().unwrap(), &rewritten.blocks).unwrap();
    make(&mut page, &edits);
    assert_eq!(read(&page.tree().unwrap()), rewritten.blocks);
}

/// The marks on all pieces of text together.
fn marks_in(blocks: &[Block]) -> usize {
    let lines = blocks.iter().filter_map(|block| block.content.as_line());
    let marks = lines.flat_map(|(_, line)| line).map(|inline| match inline {
        Inline::Text { marks, .. } => marks.len(),
        Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => 0,
    });
    marks.sum()
}

/// The marks that the edits bring into texts. All of these are changes of text, or a whole text anew.
fn marks_in_edits(edits: &[Edit]) -> usize {
    let in_runs = |runs: &[TextRun]| runs.iter().map(|run| run.marks.len()).sum::<usize>();
    let in_node = |node: &Node| match node {
        Node::Text(runs) => in_runs(runs),
        Node::Element(_) | Node::Foreign => panic!("{node:?}"),
    };
    let runs = edits.iter().map(|edit| match edit {
        Edit::ReplaceText { runs, .. } => in_runs(runs),
        Edit::FormatText { marks, .. } => marks.len(),
        Edit::Replace { nodes, .. } => nodes.iter().map(in_node).sum(),
        Edit::Insert { .. }
        | Edit::ReplaceAll { .. }
        | Edit::SetAttribute { .. }
        | Edit::AddMark { .. }
        | Edit::RemoveMark { .. } => panic!("{edit:?}"),
    });
    runs.sum()
}

/// With every second word changed, the words between them are pieces too, and each of them has all
/// comments of the text.
#[test]
fn comments_between_many_changes_are_not_repeated() {
    const WORDS: usize = 8_000;
    // Each text has as many comments as it can have. One alone has too many words to be cut at each of them,
    // and of a hundred short ones the later ones are not, when the room for more marks is used up.
    let comments = COMMENT_RANGE.overlap;
    for texts in [1, 100] {
        let line = |change: &dyn Fn(usize) -> String| -> String {
            let words = (0..WORDS / texts).map(|n| format!("{} ", change(n)));
            words.collect::<String>() + "end"
        };
        let mut run = TextRun::new(&line(&|n| format!("w{n}")));
        for n in 0..comments {
            run.marks.extend(commented("", &format!("t{n:04}")).marks);
        }
        let nodes = (0..texts).map(|n| {
            let element = Element::new("textBlock").with_attribute("id", format!("b{n}"));
            element.with_child(run.clone()).into()
        });
        let nodes: Vec<_> = nodes.collect();
        for (new, keeps_all) in [("x", true), ("*x*", false)] {
            let mut page = page(nodes.clone());
            let current = read(&page.tree().unwrap());
            let changed = line(&|n| {
                if n % 2 == 0 {
                    format!("w{n}")
                } else {
                    new.to_owned()
                }
            });
            let markdown = vec![changed; texts].join("\n\n");
            let wanted = Rewrite::Whole(&markdown);
            let rewritten = rewrite(&current, &Names::default(), wanted).unwrap();
            // Each text can be cut in two, and there is some room for more.
            let most = 2 * marks_in(&current) + 100_000;
            let marks = marks_in(&rewritten.blocks);
            assert!(marks < most, "{texts} {new}: {marks}");
            assert_eq!(rewritten.lost.is_empty(), keeps_all, "{texts} {new}");

            let edits = replace(&page.tree().unwrap(), &rewritten.blocks).unwrap();
            let marks = marks_in_edits(&edits);
            assert!(marks < most, "{texts} {new}: {marks}");
            // Of the short texts there are thousands of edits, an edit for each word that is changed.
            // Making them takes this test seconds, and shows nothing that the one text does not.
            if texts > 1 {
                assert!(edits.len() > 2_000, "{texts} {new}: {}", edits.len());
                continue;
            }
            make(&mut page, &edits);
            assert_eq!(read(&page.tree().unwrap()), rewritten.blocks);
        }
    }
}

/// Whoever reads what somebody has sent has to know before what that takes.
#[test]
fn reading_takes_no_more_memory_than_is_said() {
    let units = [
        "a*",
        "*a*b",
        "_a_ ",
        "**a**b",
        "~~a~~ ",
        "[",
        "[a](b) ",
        "![a](b) ",
        "`a",
        "<a",
        "<!--",
        "a\n",
        "a\n\n",
        "- a\n",
        ">",
        "> a\n",
        "1. a\n",
        "\\*",
        "&",
        "&amp;",
        "|a",
        "|a|\n|-|\n|b|\n\n",
        "# a\n",
        "snake_case ",
        "some words here ",
        "a  \n",
        "[a]: b\n",
        "\t",
        "- ",
        "http://a.b ",
        "a@b.c ",
        "$a$ ",
        "[^a] ",
        "---\n",
        "\r",
        "```\na\n```\n",
        "<details><summary>a</summary>\n\n",
        "<u>a</u>",
        "[!NOTE]\n",
        ":-",
        "é*",
        "'",
        "\"a\" ",
        "- [ ] a\n",
    ];
    let units = units.map(|unit| (unit, unit.repeat((256 << 10) / unit.len())));
    let mut too_much = Vec::new();
    for (what, markdown) in units.into_iter().chain(hostile()) {
        let taken = allocation_counter::measure(|| drop(parse(&markdown)));
        let (said, taken) = (weigh_markdown(&markdown), taken.bytes_max);
        println!("{what:?}: {} bytes, {taken} of {said}", markdown.len());
        if taken > said as u64 + (64 << 10) {
            too_much.push(what);
        }
    }
    assert_eq!(too_much, [""; 0]);
    let prose =
        "Some words, with `code`, a [link](https://example.org) and *one* more.\n\n".repeat(1_000);
    assert!(weigh_markdown(&prose) < 100 * prose.len());
}

#[test]
fn the_limits_are_told() {
    let max = 8 * MIB;
    let error = parse(&"a".repeat(max + 1)).unwrap_err();
    assert_eq!(
        error,
        ParseError::TooLong {
            bytes: max + 1,
            max
        }
    );

    let max = WIRE_LIMITS.page_blocks;
    assert_eq!(parse(&"- a\n".repeat(max)).unwrap().blocks.len(), max);
    let error = ParseError::TooManyBlocks { max };
    assert_eq!(parse(&"- a\n".repeat(max + 1)).unwrap_err(), error);
    let cells = |rows| format!("|a|\n|-|\n{}", "|a|\n".repeat(rows));
    assert!(parse(&cells(max - 2)).is_ok());
    assert_eq!(parse(&cells(max - 1)).unwrap_err(), error);
}

/// A page of 16 MiB can hold this, and it would become gigabytes of Markdown.
#[test]
fn markdown_that_would_be_huge_is_refused() {
    let mut code: Vec<_> = (0..32)
        .map(|n| {
            block(
                &format!("q{n}"),
                n,
                BlockContent::Quote { text: Vec::new() },
            )
        })
        .collect();
    let lines = BlockContent::Code {
        language: None,
        long_lines: LongLines::default(),
        text: "\n".repeat(8 * MIB),
    };
    code.push(block("code", 32, lines));

    let error = RenderError::TooLong { max: 64 * MIB };
    assert_eq!(render(&code, &Names::default()), Err(error));
}

/// A few kilobytes of merged cells and empty rows would become millions of cells.
#[test]
fn a_table_with_too_many_merged_cells_is_refused() {
    let cell = |columns: u8, rows: u8| TableCell {
        kind: CellKind::Data,
        columns: CellSpan::try_from(columns).unwrap(),
        rows: CellSpan::try_from(rows).unwrap(),
        text: vec![text("a")],
    };
    let table = |rows| BlockContent::Table { rows };
    let empty = |rows| vec![TableRow { cells: Vec::new() }; rows];
    let mut wide = empty(1_001);
    wide[0].cells = vec![cell(100, 1); 200];
    let merged = vec![
        TableRow {
            cells: vec![cell(100, 100); 3_000]
        };
        100
    ];
    let mut uneven = empty(30_000);
    uneven[0].cells = vec![cell(1, 1); 30_000];
    let mut small = empty(100);
    small[0].cells = vec![cell(100, 1); 9];

    let max = 100_000;
    let error = RenderError::TooManyFillers { max };
    let page = |contents: Vec<BlockContent>| -> Vec<Block> {
        contents.into_iter().map(Block::new).collect()
    };
    for rows in [wide, merged, uneven] {
        assert_eq!(
            render(&page(vec![table(rows)]), &Names::default()),
            Err(error)
        );
    }
    // All tables of a page count.
    let small = || table(small.clone());
    assert!(render(&page(vec![small()]), &Names::default()).is_ok());
    assert_eq!(
        render(&page(vec![small(), small()]), &Names::default()),
        Err(error)
    );
    // A large one with a cell in every place is fine.
    let full = vec![
        TableRow {
            cells: vec![cell(1, 1); 150]
        };
        1_000
    ];
    assert!(render(&page(vec![table(full)]), &Names::default()).is_ok());
}

/// `cargo nextest run --release -p zettel-doc --run-ignored only --no-capture`
#[test]
#[ignore = "prints timings, checks nothing"]
fn timings() {
    let line = "The quarterly *roadmap* review covers `parsing`, [plans](https://example.org) and \
                customer feedback; see planning-notes.md for **running costs**. "
        .repeat(4);
    let page =
        format!("# Notes\n\n{line}\n\n- {line}\n  - {line}\n\n| a | b |\n| - | - |\n| c | d |\n\n");
    let mixed = filled(&page, 8 * MIB);
    let paragraph = filled(&format!("{line}\n"), 8 * MIB);
    let one_line = "a ".repeat(4 * MIB);
    for (what, markdown) in [
        ("mixed", mixed),
        ("one paragraph", paragraph),
        ("one line", one_line),
    ] {
        let start = Instant::now();
        let parsed = parse(&markdown).unwrap();
        let read = start.elapsed();
        let start = Instant::now();
        let written = render(&parsed.blocks, &Names::default()).unwrap();
        println!(
            "{what}: {} blocks, parse {read:?}, render {:?}, {} bytes",
            parsed.blocks.len(),
            start.elapsed(),
            written.markdown.len()
        );
    }
}
