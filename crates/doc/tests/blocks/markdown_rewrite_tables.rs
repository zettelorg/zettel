//! Changing a table through the Markdown of its page.

use zettel_api::{BlockContent, CellKind, Mark, MarkdownLoss, TableCell, TableRow};
use zettel_doc::markdown::Losses;

use crate::markdown_rewrite::{assert_rewritten, colored, exchange, whole};
use crate::markdown_support::{cell, one};
use crate::support::{marked, text};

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

/// Markdown has no header cells but those of the first row, and makes all of that one. A row that says something else
/// is another one, and still stands where the old one did.
#[test]
fn a_row_that_is_written_anew_keeps_the_header_cells_of_the_table() {
    let row = |kinds: [CellKind; 2], lines: [&str; 2]| TableRow {
        cells: kinds
            .into_iter()
            .zip(lines)
            .map(|(kind, line)| cell(kind, 1, 1, vec![text(line)]))
            .collect(),
    };
    let table = |kinds: &[[CellKind; 2]], lines: &[[&str; 2]]| {
        let rows = kinds.iter().zip(lines);
        one(BlockContent::Table {
            rows: rows.map(|(kinds, lines)| row(*kinds, *lines)).collect(),
        })
    };
    let first = ["Buy the milk and the bread", "Olga does it on Monday"];
    let second = ["Clean the kitchen and the hall", "Adam does it on Friday"];
    let other = ["Trains leave at nine", "from another town tomorrow"];
    let (header, data) = (CellKind::Header, CellKind::Data);
    let column = [header, data];
    let none = [data, data];
    // The old rows, and the new ones: one written anew, and that together with one more and with one less.
    for (kinds, have, want) in [
        (column, vec![first, second], vec![first, other]),
        (column, vec![first, second], vec![first, other, second]),
        (column, vec![first, second], vec![first, other, ["x", "y"]]),
        (column, vec![first, second, ["x", "y"]], vec![first, other]),
        (none, vec![first, second], vec![other, second]),
        (none, vec![first, second], vec![other, first, second]),
        (none, vec![first, second], vec![other]),
    ] {
        let of = |lines: &[[&str; 2]]| table(&vec![kinds; lines.len()], lines);
        let line = |[a, b]: &[&str; 2]| format!("| {a} | {b} |\n");
        let mut markdown: Vec<_> = want.iter().map(line).collect();
        markdown.insert(1, "|-|-|\n".to_owned());
        assert_rewritten(whole(&of(&have), &markdown.concat()), &of(&want), &[]);
    }
    // Headers on two sides: only the first row has them everywhere.
    let kinds = [[header, header], column, column];
    let current = table(&kinds[..2], &[first, second]);
    let [a, b, c] = [first, other, ["x", "y"]].map(|[a, b]| format!("| {a} | {b} |"));
    let rewritten = whole(&current, &format!("{a}\n|-|-|\n{b}\n{c}\n"));
    assert_rewritten(rewritten, &table(&kinds, &[first, other, ["x", "y"]]), &[]);
}
