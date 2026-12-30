//! Changes a table cell by cell.
//!
//! So what somebody types in another cell stays there, and so do the widths of the columns, which
//! blocks do not know.

use std::collections::HashMap;
use std::hash::Hash;
use std::ops::Range;

use zettel_api::{CellSpan, TableCell, TableRow};

use super::change_line::{Changes, child};
use super::likeness::RowTraits;
use super::sequence::{Pair, best_pairs, between, common_sequence};
use super::write::{ReadOnly, Threads, cell, cell_attributes, row};
use crate::engine::{AttrValue, Edit, Element, Node, NodePath};
use crate::schema::{NodeKind, attribute};

/// The rows of a table and their cells, or `None` if there is something else in it.
fn cells(table: &Element) -> Option<Vec<Vec<&Element>>> {
    let of_kind = |parent: &'_ Element, kinds: &[NodeKind]| {
        let kind = |element: &Element| NodeKind::from_name(&element.name);
        parent.children.iter().all(|node| match node {
            Node::Element(element) => kind(element).is_some_and(|kind| kinds.contains(&kind)),
            Node::Text(_) | Node::Foreign => false,
        })
    };
    let is_table = of_kind(table, &[NodeKind::TableRow]);
    let mut rows = elements(table);
    let is_whole =
        is_table && rows.all(|row| of_kind(row, &[NodeKind::TableCell, NodeKind::TableHeader]));
    is_whole.then(|| elements(table).map(|row| elements(row).collect()).collect())
}

fn elements(parent: &Element) -> impl Iterator<Item = &Element> {
    parent.children.iter().filter_map(|node| match node {
        Node::Element(element) => Some(element),
        Node::Text(_) | Node::Foreign => None,
    })
}

/// What to do with the children of a node, from the last to the first.
enum Step {
    /// This one becomes that one.
    Change(Pair),
    /// These are replaced by those.
    Replace(Range<usize>, Range<usize>),
}

/// The steps from one list to another. Pairs of the same things stay, and of the others those are
/// changed into each other that are most alike. `alike` gets their places in both lists, and says `None` for two that
/// have nothing to do with each other.
fn steps<T: Eq + Hash>(
    have: &[T],
    want: &[T],
    alike: impl Fn(usize, usize) -> Option<u32>,
) -> Vec<Step> {
    /// The most combinations that are looked at in one place.
    const MAX_COMBINATIONS: usize = 10_000;

    let mut pairs = common_sequence(have, want);
    for (a, b) in between(&pairs, have.len(), want.len()) {
        if a.len().saturating_mul(b.len()) > MAX_COMBINATIONS {
            pairs.extend(a.zip(b).map(|(have, want)| Pair { have, want }));
            continue;
        }
        let value = |x: usize, y: usize| alike(a.start + x, b.start + y).map(|alike| 1 + alike);
        let found = best_pairs(a.len(), b.len(), value).into_iter();
        pairs.extend(found.map(|pair| Pair {
            have: a.start + pair.have,
            want: b.start + pair.want,
        }));
    }
    pairs.sort_by_key(|pair| pair.have);
    let mut steps = Vec::new();
    let gaps = between(&pairs, have.len(), want.len());
    for (index, (a, b)) in gaps.into_iter().enumerate() {
        if let Some(pair) = index.checked_sub(1).and_then(|before| pairs.get(before))
            && have[pair.have] != want[pair.want]
        {
            steps.push(Step::Change(*pair));
        }
        if !a.is_empty() || !b.is_empty() {
            steps.push(Step::Replace(a, b));
        }
    }
    steps.reverse();
    steps
}

impl Changes<'_> {
    /// Makes the table at `path` have the wanted rows.
    pub(super) fn table(
        &mut self,
        path: &NodePath,
        table: &Element,
        have: &[TableRow],
        want: &[TableRow],
    ) -> Result<(), ReadOnly> {
        let new_rows = NewRows::for_table(table, have);
        let Some(cells) = cells(table) else {
            let nodes = new_rows.nodes(want, self.threads)?;
            self.replace(path, 0..table.children.len(), nodes);
            return Ok(());
        };
        let traits = |rows: &[TableRow]| -> Vec<RowTraits> {
            let cells =
                |row: &TableRow| RowTraits::of(row.cells.iter().map(|cell| cell.text.as_slice()));
            rows.iter().map(cells).collect()
        };
        let (old, new) = (traits(have), traits(want));
        let alike = |have: usize, want: usize| old[have].alike(&new[want]);
        self.within(table.children.len(), |changes| {
            for step in steps(have, want, alike) {
                match step {
                    Step::Change(pair) => {
                        let (have, want) = (&have[pair.have].cells, &want[pair.want].cells);
                        let (path, cells) = (child(path, pair.have), &cells[pair.have]);
                        changes
                            .within(cells.len(), |changes| changes.row(&path, cells, have, want))?;
                    }
                    Step::Replace(old, new) => {
                        let nodes = new_rows.nodes(&want[new], changes.threads)?;
                        changes.replace(path, old, nodes);
                    }
                }
            }
            Ok(())
        })
    }

    fn row(
        &mut self,
        path: &NodePath,
        cells: &[&Element],
        have: &[TableCell],
        want: &[TableCell],
    ) -> Result<(), ReadOnly> {
        // Cells belong to columns: with as many as before, each is the one in the same place.
        if have.len() == want.len() {
            for index in (0..have.len()).rev() {
                self.cell(path, index, cells[index], &have[index], &want[index])?;
            }
            return Ok(());
        }
        for step in steps(have, want, |_, _| Some(0)) {
            match step {
                Step::Change(pair) => {
                    let (index, want) = (pair.have, &want[pair.want]);
                    self.cell(path, index, cells[index], &have[index], want)?;
                }
                Step::Replace(old, new) => {
                    let nodes = want[new].iter().map(|want| cell(want, self.threads));
                    let nodes = nodes.collect::<Result<_, _>>()?;
                    self.replace(path, old, nodes);
                }
            }
        }
        Ok(())
    }

    fn cell(
        &mut self,
        row: &NodePath,
        index: usize,
        element: &Element,
        have: &TableCell,
        want: &TableCell,
    ) -> Result<(), ReadOnly> {
        if have == want {
            return Ok(());
        }
        if have.kind != want.kind {
            // Another node, but for the same column.
            let mut new = cell(want, self.threads)?;
            if let (Node::Element(new), Some(widths)) =
                (&mut new, element.attributes.get(attribute::COLUMN_WIDTHS))
                && have.columns == want.columns
            {
                let name = attribute::COLUMN_WIDTHS.to_owned();
                new.attributes.insert(name, widths.clone());
            }
            self.push(Edit::Replace {
                parent: row.clone(),
                range: index..index + 1,
                nodes: vec![new],
            });
            return Ok(());
        }
        let path = child(row, index);
        let (old, new) = (cell_attributes(have), cell_attributes(want));
        for name in [attribute::COLUMNS, attribute::ROWS] {
            if old.get(name) != new.get(name) {
                self.push(Edit::SetAttribute {
                    element: path.clone(),
                    name: name.to_owned(),
                    value: new.get(name).cloned().unwrap_or(AttrValue::Null),
                });
            }
        }
        if have.text != want.text {
            self.line(&path, element, &want.text)?;
        }
        Ok(())
    }

    /// Puts new rows or cells in the place of others.
    fn replace(&mut self, path: &NodePath, range: Range<usize>, nodes: Vec<Node>) {
        self.push(Edit::Replace {
            parent: path.clone(),
            range,
            nodes,
        });
    }
}

/// Makes rows for a table that is there already, with what blocks do not know about it.
pub(super) struct NewRows<'a> {
    /// The rows there are, by what they say.
    rows: HashMap<&'a TableRow, &'a Element>,
    /// The width of each column, if the first row has a cell for each.
    widths: Vec<Option<&'a AttrValue>>,
}

impl<'a> NewRows<'a> {
    pub(super) fn for_table(table: &'a Element, have: &'a [TableRow]) -> Self {
        if cells(table).is_none() {
            return Self {
                rows: HashMap::new(),
                widths: Vec::new(),
            };
        }
        let first = elements(table).next().into_iter().flat_map(elements);
        let width = |cell: &'a Element| cell.attributes.get(attribute::COLUMN_WIDTHS);
        Self {
            rows: have.iter().zip(elements(table)).collect(),
            widths: match have.first().is_some_and(is_simple) {
                true => first.map(width).collect(),
                false => Vec::new(),
            },
        }
    }

    /// A row that says what an old one does is a copy of it: it has moved. Any other has the widths of
    /// its columns.
    pub(super) fn nodes(
        &self,
        want: &[TableRow],
        threads: &Threads<'_>,
    ) -> Result<Vec<Node>, ReadOnly> {
        let node = |want: &TableRow| {
            if let Some(same) = self.rows.get(want) {
                return Ok((*same).clone().into());
            }
            let mut node = row(want, threads)?;
            if let Node::Element(row) = &mut node
                && is_simple(want)
                && want.cells.len() == self.widths.len()
            {
                for (cell, width) in row.children.iter_mut().zip(&self.widths) {
                    if let (Node::Element(cell), Some(width)) = (cell, width) {
                        let name = attribute::COLUMN_WIDTHS.to_owned();
                        cell.attributes.insert(name, (*width).clone());
                    }
                }
            }
            Ok(node)
        };
        want.iter().map(node).collect()
    }
}

/// Whether each cell is in the column that its place in the row says.
fn is_simple(row: &TableRow) -> bool {
    row.cells.iter().all(|cell| cell.columns == CellSpan::MIN)
}
