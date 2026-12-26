//! Changes a table cell by cell.
//!
//! So what somebody types in another cell stays there, and so do the widths of the columns, which
//! blocks do not know.

use std::hash::Hash;
use std::ops::Range;

use zettel_api::{TableCell, TableRow};

use super::change_line::{Changes, child};
use super::sequence::{Pair, best_pairs, between, common_sequence};
use super::write::{ReadOnly, cell, cell_attributes, row};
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
/// changed into each other that are most alike.
fn steps<T: Eq + Hash>(have: &[T], want: &[T], alike: impl Fn(&T, &T) -> u32) -> Vec<Step> {
    /// The most combinations that are looked at in one place.
    const MAX_COMBINATIONS: usize = 10_000;

    let mut pairs = common_sequence(have, want);
    for (a, b) in between(&pairs, have.len(), want.len()) {
        if a.len().saturating_mul(b.len()) > MAX_COMBINATIONS {
            pairs.extend(a.zip(b).map(|(have, want)| Pair { have, want }));
            continue;
        }
        let value = |x: usize, y: usize| Some(1 + alike(&have[a.start + x], &want[b.start + y]));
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
        let Some(cells) = cells(table) else {
            return self.children(path, 0..table.children.len(), want, row);
        };
        let alike = |have: &TableRow, want: &TableRow| {
            let cells = have.cells.iter().zip(&want.cells);
            u32::try_from(cells.filter(|(a, b)| a == b).count()).unwrap_or(u32::MAX / 2)
        };
        for step in steps(have, want, alike) {
            match step {
                Step::Change(pair) => {
                    let (have, want) = (&have[pair.have].cells, &want[pair.want].cells);
                    self.row(&child(path, pair.have), &cells[pair.have], have, want)?;
                }
                Step::Replace(old, new) => self.children(path, old, &want[new], row)?,
            }
        }
        Ok(())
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
        for step in steps(have, want, |_, _| 0) {
            match step {
                Step::Change(pair) => {
                    let (index, want) = (pair.have, &want[pair.want]);
                    self.cell(path, index, cells[index], &have[index], want)?;
                }
                Step::Replace(old, new) => self.children(path, old, &want[new], cell)?,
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
            self.edits.push(Edit::Replace {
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
                self.edits.push(Edit::SetAttribute {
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
    fn children<T>(
        &mut self,
        path: &NodePath,
        range: Range<usize>,
        want: &[T],
        node: impl Fn(&T, &super::write::Threads<'_>) -> Result<Node, ReadOnly>,
    ) -> Result<(), ReadOnly> {
        let nodes = want.iter().map(|want| node(want, self.threads));
        self.edits.push(Edit::Replace {
            parent: path.clone(),
            range,
            nodes: nodes.collect::<Result<_, _>>()?,
        });
        Ok(())
    }
}
