//! A table is changed cell by cell.

use zettel_api::{BlockContent, CellKind, TableCell, TableRow};
use zettel_doc::blocks::{read, replace};
use zettel_doc::engine::{DocEngine, Edit, Element, Node, NodePath, OctoEngine, TextRun};

use crate::changes::{contents, element, plan, replaced, while_typing};
use crate::markdown_support::cell;
use crate::support::{make, page, text};

pub(crate) fn data(line: &str) -> TableCell {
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
