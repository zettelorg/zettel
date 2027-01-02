//! Plain text of a document.

use super::{Block, Document, Inline};

impl Document {
    /// All text in reading order, one line per text block, with code, captions and the
    /// alternative text of images. Formatting and link targets are left out.
    #[must_use]
    pub fn plain_text(&self) -> String {
        let mut lines = Vec::new();
        collect(&self.blocks, &mut lines);
        lines.join("\n")
    }
}

/// The text of a line; a line break counts as a newline.
fn line_text(line: &[Inline]) -> String {
    line.iter()
        .map(|inline| match inline {
            Inline::Text(run) => run.text.as_str(),
            Inline::HardBreak => "\n",
        })
        .collect()
}

fn collect(blocks: &[Block], lines: &mut Vec<String>) {
    for block in blocks {
        match block {
            Block::Text(text) => {
                lines.push(line_text(&text.line));
                collect(&text.children, lines);
            }
            Block::Code(code) => lines.push(code.text.clone()),
            Block::Table(table) => {
                push_text(line_text(&table.caption), lines);
                for cell in table.rows.iter().flat_map(|row| &row.cells) {
                    collect(&cell.blocks, lines);
                }
            }
            Block::Image(image) => {
                push_text(image.alt.clone(), lines);
                push_text(line_text(&image.caption), lines);
            }
            Block::File(file) => lines.push(file.name.clone()),
            Block::Database { title, .. } => lines.push(title.clone()),
            Block::Divider => {}
        }
    }
}

fn push_text(text: String, lines: &mut Vec<String>) {
    if !text.is_empty() {
        lines.push(text);
    }
}
