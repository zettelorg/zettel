//! Markdown that is made to cost much. Every one of these would take minutes or gigabytes if the
//! work grew with the square of its size, and the test runner stops a test after a minute.

use std::fmt::Write as _;
use std::time::Instant;

use zettel_api::{BlockContent, CellKind, CellSpan, MarkdownLoss, TableCell, TableRow};
use zettel_doc::markdown::{Names, ParseError, RenderError, parse, render};

use crate::support::{block, text};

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
    for (what, markdown) in hostile() {
        let start = Instant::now();
        let parsed = match parse(&markdown) {
            Ok(parsed) => parsed,
            Err(error) => {
                assert_eq!(error, ParseError::TooManyBlocks { max: 100_000 }, "{what}");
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

    let max = 100_000;
    assert_eq!(parse(&"- a\n".repeat(max)).unwrap().blocks.len(), max);
    let error = ParseError::TooManyBlocks { max };
    assert_eq!(parse(&"- a\n".repeat(max + 1)).unwrap_err(), error);
    let cells = |rows| format!("|a|\n|-|\n{}", "|a|\n".repeat(rows));
    assert!(parse(&cells(max - 2)).is_ok());
    assert_eq!(parse(&cells(max - 1)).unwrap_err(), error);
}

/// A page of 16 MiB can hold these, and each would become gigabytes of Markdown.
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
    let text = "\n".repeat(8 * MIB);
    let language = None;
    code.push(block("code", 32, BlockContent::Code { language, text }));

    let cell = |columns: u8, rows: u8| TableCell {
        kind: CellKind::Data,
        columns: CellSpan::try_from(columns).unwrap(),
        rows: CellSpan::try_from(rows).unwrap(),
        text: vec![self::text("a")],
    };
    let table = |rows| vec![block("t", 0, BlockContent::Table { rows })];
    let merged = vec![
        TableRow {
            cells: vec![cell(100, 100); 3_000]
        };
        100
    ];
    let mut uneven = vec![TableRow {
        cells: vec![cell(1, 1); 30_000],
    }];
    uneven.resize(30_000, TableRow { cells: Vec::new() });

    let error = RenderError::TooLong { max: 64 * MIB };
    for blocks in [code, table(merged), table(uneven)] {
        assert_eq!(render(&blocks, &Names::default()), Err(error));
    }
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
