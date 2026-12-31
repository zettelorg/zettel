//! What stands where the parser finds no Markdown: in a block of HTML, and behind the last column of a table.

use pulldown_cmark::{Event, Tag};
use zettel_api::BlockContent;

use super::super::inline::{Piece, is_break};
use super::super::{SEPARATOR, toggle};
use super::{Builder, Container, ParseError, parser};

impl Builder<'_> {
    /// The cells of a row past the number of columns, which the parser leaves out as GitHub does.
    pub(super) fn further_cells(&mut self, row: &str) -> Result<(), ParseError> {
        let row = row.trim().trim_start_matches('|').trim_end();
        if row.is_empty() {
            return Ok(());
        }
        // The one form of `\|` in a table, even in code, that is not the end of a cell.
        let row = row.strip_suffix('|').unwrap_or(row).replace("\\|", "\0");
        for cell in row.split('|') {
            let cell = cell.replace('\0', "|");
            let line = self.one_line(cell.trim());
            let text = self.read_text(line);
            self.add_cell(text)?;
        }
        Ok(())
    }

    /// Finds the ends of toggles in a block of HTML. Everything else in it is text.
    pub(super) fn html_block(&mut self, html: &str) -> Result<(), ParseError> {
        let mut rest = html;
        let mut text = String::new();
        while !rest.is_empty() {
            if let Some((summary, after)) = toggle::begin(rest) {
                self.html_text(&mut text)?;
                self.begin_block()?;
                let line = self.one_line(&summary);
                let text = self.read_text(line);
                self.open(BlockContent::Toggle { text })?;
                rest = after;
                continue;
            }
            let (line, after) = toggle::split_line(rest);
            let is_toggle =
                |container: &Container| matches!(container, Container::Host { is_toggle: true });
            if line.trim() == toggle::END && self.containers.last().is_some_and(is_toggle) {
                self.html_text(&mut text)?;
                self.begin_block()?;
                self.containers.pop();
                self.level -= 1;
            } else {
                text.push_str(line);
                text.push('\n');
            }
            rest = after;
        }
        self.html_text(&mut text)
    }

    fn html_text(&mut self, text: &mut String) -> Result<(), ParseError> {
        let html = std::mem::take(text);
        let html = html.trim_end();
        if html.is_empty() || html == SEPARATOR {
            return Ok(());
        }
        self.piece(match is_break(html) {
            true => Piece::Html(html.to_owned().into()),
            false => Piece::Text(html.to_owned().into()),
        });
        self.end_line()
    }

    fn one_line<'m>(&self, markdown: &'m str) -> Vec<Piece<'m>> {
        let mut line = one_line(markdown);
        if !self.has_ids {
            line.iter_mut().for_each(Piece::forget_ids);
        }
        line
    }
}

/// Markdown that can only be a line of text. What would be a block of its own stays as it is.
fn one_line(markdown: &str) -> Vec<Piece<'_>> {
    let mut events = parser(markdown);
    if !matches!(events.next(), Some(Event::Start(Tag::Paragraph))) {
        let text = Some(markdown).filter(|text| !text.trim().is_empty());
        return text
            .map(|text| Piece::Text(text.into()))
            .into_iter()
            .collect();
    }
    events.filter_map(|event| Piece::of(event).ok()).collect()
}
