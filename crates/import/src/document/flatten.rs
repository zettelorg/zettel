//! Limiting how deep blocks nest.

use super::{Block, Table, TextBlock, TextKind};

/// Deepest nesting in a converted [`super::Document`]: a top-level block is at level 1, and the
/// blocks nested in a text block or in a table cell are one level further down.
pub const MAX_NESTING: usize = 32;

/// Moves blocks nested deeper than [`MAX_NESTING`] up to that level, in reading order. Returns the
/// blocks and how many of them had to give up what was inside.
///
/// The recursion is as deep as the blocks are nested, which the markup's own limit bounds.
pub(crate) fn flatten(blocks: Vec<Block>) -> (Vec<Block>, usize) {
    let mut moved = 0;
    let blocks = at_level(blocks, 1, &mut moved);
    (blocks, moved)
}

fn at_level(blocks: Vec<Block>, level: usize, moved: &mut usize) -> Vec<Block> {
    if level < MAX_NESTING {
        return blocks
            .into_iter()
            .map(|block| descend(block, level, moved))
            .collect();
    }
    let mut flat = Vec::with_capacity(blocks.len());
    for block in blocks {
        if nests(&block) {
            *moved += 1;
            spill(block, &mut flat);
        } else {
            flat.push(block);
        }
    }
    flat
}

fn descend(block: Block, level: usize, moved: &mut usize) -> Block {
    match block {
        Block::Text(mut text) => {
            text.children = at_level(text.children, level + 1, moved);
            Block::Text(text)
        }
        Block::Table(mut table) => {
            for cell in table.rows.iter_mut().flat_map(|row| &mut row.cells) {
                cell.blocks = at_level(std::mem::take(&mut cell.blocks), level + 1, moved);
            }
            Block::Table(table)
        }
        Block::Code(_)
        | Block::Divider
        | Block::Image(_)
        | Block::File(_)
        | Block::Database { .. } => block,
    }
}

/// Whether there are blocks inside this one.
fn nests(block: &Block) -> bool {
    match block {
        Block::Text(text) => !text.children.is_empty(),
        Block::Table(table) => {
            let mut cells = table.rows.iter().flat_map(|row| &row.cells);
            cells.any(|cell| !cell.blocks.is_empty())
        }
        Block::Code(_)
        | Block::Divider
        | Block::Image(_)
        | Block::File(_)
        | Block::Database { .. } => false,
    }
}

/// Puts a block and everything below it next to each other.
fn spill(block: Block, flat: &mut Vec<Block>) {
    match block {
        Block::Text(mut text) => {
            let children = std::mem::take(&mut text.children);
            flat.push(Block::Text(text));
            children.into_iter().for_each(|child| spill(child, flat));
        }
        Block::Table(Table { caption, rows }) => {
            if !caption.is_empty() {
                flat.push(Block::Text(TextBlock {
                    kind: TextKind::Paragraph,
                    line: caption,
                    children: Vec::new(),
                }));
            }
            rows.into_iter()
                .flat_map(|row| row.cells)
                .flat_map(|cell| cell.blocks)
                .for_each(|block| spill(block, flat));
        }
        Block::Code(_)
        | Block::Divider
        | Block::Image(_)
        | Block::File(_)
        | Block::Database { .. } => flat.push(block),
    }
}

/// How deep blocks nest; 0 if there are none.
#[cfg(test)]
pub(crate) fn nesting(blocks: &[Block]) -> usize {
    let below = |block: &Block| match block {
        Block::Text(text) => nesting(&text.children),
        Block::Table(table) => {
            let cells = table.rows.iter().flat_map(|row| &row.cells);
            cells.map(|cell| nesting(&cell.blocks)).max().unwrap_or(0)
        }
        Block::Code(_)
        | Block::Divider
        | Block::Image(_)
        | Block::File(_)
        | Block::Database { .. } => 0,
    };
    blocks
        .iter()
        .map(|block| 1 + below(block))
        .max()
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::super::{CellKind, Document, Inline, Marks, TableCell, TableRow, TextRun};
    use super::*;

    fn paragraph(text: &str, children: Vec<Block>) -> Block {
        Block::Text(TextBlock {
            kind: TextKind::Paragraph,
            line: vec![Inline::Text(TextRun {
                text: text.to_owned(),
                marks: Marks::default(),
                link: None,
            })],
            children,
        })
    }

    #[test]
    fn deep_blocks_move_up_and_keep_their_order() {
        let mut blocks = Vec::new();
        for level in (1..=100).rev() {
            let text = level.to_string();
            blocks = match level {
                40 => vec![Block::Table(Table {
                    caption: vec![Inline::HardBreak],
                    rows: vec![TableRow {
                        cells: vec![TableCell {
                            kind: CellKind::Data,
                            columns: 1,
                            rows: 1,
                            blocks,
                        }],
                    }],
                })],
                _ => vec![
                    paragraph(&text, blocks),
                    paragraph(&format!("after {text}"), vec![]),
                ],
            };
        }
        let before = Document { blocks };
        assert_eq!(nesting(&before.blocks), 100);
        let text = before.plain_text();
        let (blocks, moved) = flatten(before.blocks);
        assert_eq!(nesting(&blocks), MAX_NESTING);
        assert!(moved > 0);
        assert_eq!(Document { blocks }.plain_text(), text);
    }

    #[test]
    fn shallow_blocks_are_left_alone() {
        let mut blocks = Vec::new();
        for _ in 0..MAX_NESTING {
            blocks = vec![paragraph("x", blocks)];
        }
        assert_eq!(flatten(blocks.clone()), (blocks, 0));
    }
}
