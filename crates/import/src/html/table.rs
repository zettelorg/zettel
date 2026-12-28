//! Tables.

use super::Converter;
use super::dom::NodeId;
use super::line::{Flow, Style, join_lines, text_block};
use crate::document::{Block, CellKind, Inline, Table, TableCell, TableRow, TextKind};

/// Largest span the HTML standard allows for columns; used for rows too.
const MAX_SPAN: u16 = 1000;

impl Converter<'_> {
    pub(super) fn table(&mut self, id: NodeId, style: &Style, flow: &mut Flow) {
        // The width of a figure around the table is not that of the images in it.
        let style = &Style {
            figure_width: None,
            ..style.clone()
        };
        let mut parts = Parts::default();
        self.table_children(id, style, &mut parts);
        // Whatever the table cannot hold goes above it, where a browser would show it.
        flow.append(self.finish(parts.stray));
        if !parts.rows.is_empty() {
            flow.block(Block::Table(Table {
                caption: parts.caption,
                rows: parts.rows,
            }));
        } else if !parts.caption.is_empty() {
            flow.block(text_block(TextKind::Paragraph, parts.caption, Vec::new()));
        }
    }

    fn table_children(&mut self, id: NodeId, style: &Style, parts: &mut Parts) {
        let dom = self.dom;
        for child in dom.children(id) {
            match dom.tag(child) {
                "thead" | "tbody" | "tfoot" | "colgroup" | "col" => {
                    self.table_children(child, style, parts)
                }
                "tr" => self.row(child, style, parts),
                "caption" => match join_lines(self.blocks(child, style)) {
                    Ok(line) => parts.caption.extend(line),
                    Err(blocks) => parts.stray.append(blocks),
                },
                _ => self.node(child, style, &mut parts.stray),
            }
        }
    }

    fn row(&mut self, id: NodeId, style: &Style, parts: &mut Parts) {
        let dom = self.dom;
        let mut cells = Vec::new();
        for child in dom.children(id) {
            let kind = match dom.tag(child) {
                "th" => CellKind::Header,
                "td" => CellKind::Data,
                _ => {
                    self.node(child, style, &mut parts.stray);
                    continue;
                }
            };
            cells.push(TableCell {
                kind,
                columns: self.span_of(child, "colspan"),
                rows: self.span_of(child, "rowspan"),
                blocks: self.blocks(child, style),
            });
        }
        parts.rows.push(TableRow { cells });
    }

    fn span_of(&self, cell: NodeId, attribute: &str) -> u16 {
        self.dom
            .attribute(cell, attribute)
            .and_then(|span| span.trim().parse::<u16>().ok())
            .unwrap_or(1)
            .clamp(1, MAX_SPAN)
    }
}

#[derive(Default)]
struct Parts {
    caption: Vec<Inline>,
    rows: Vec<TableRow>,
    stray: Flow,
}
