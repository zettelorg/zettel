//! Lines of text, with their marks and links.

use std::sync::Arc;

use zettel_api::{ImportWarning, Inline, LinkHref, Mark, PageTitle};
use zettel_import::{Inline as Piece, LinkTarget, Mark as Look, Marks, NoteLinkText, TextRun};

use super::Page;
use super::budget::of_mark;
use super::color::nearest;

/// What makes several pieces of text one link.
fn target(piece: &Piece) -> Option<&Arc<LinkTarget>> {
    match piece {
        Piece::Text(run) => run.link.as_ref(),
        Piece::HardBreak => None,
    }
}

/// The address, if a link can have it here. What does not belong in one is written as browsers do.
fn web_address(url: &str) -> Option<LinkHref> {
    let encoded = || {
        let bytes = url.bytes().map(|byte| match byte {
            0x21..=0x7e => char::from(byte).to_string(),
            other => format!("%{other:02X}"),
        });
        LinkHref::parse(&bytes.collect::<String>()).ok()
    };
    LinkHref::parse(url).ok().or_else(encoded)
}

/// Where the text of a link leads on the page.
enum Leads {
    /// To the page with this title, which stands there by itself.
    Title(Inline),
    To(LinkHref),
    /// Nowhere. This is to be read behind the text.
    Nowhere {
        says: Option<String>,
    },
}

/// A formula without the signs that Trilium writes around it.
fn source_of(formula: &str) -> &str {
    let trimmed = formula.trim();
    [("\\(", "\\)"), ("\\[", "\\]")]
        .iter()
        .find_map(|(begin, end)| trimmed.strip_prefix(begin)?.strip_suffix(end))
        .map_or(formula, str::trim)
}

impl Page<'_> {
    pub(super) fn line(&mut self, pieces: &[Piece]) -> Vec<Inline> {
        let mut line = Vec::new();
        let same = |a: &Piece, b: &Piece| match (target(a), target(b)) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            (Some(_), None) | (None, Some(_)) => false,
        };
        for part in pieces.chunk_by(same) {
            match part.first().and_then(target) {
                Some(target) => self.linked(part, target, &mut line),
                None => self.pieces(part, None, &mut line),
            }
        }
        line
    }

    /// The same in italics, for a caption.
    pub(super) fn caption(&mut self, pieces: &[Piece]) -> Vec<Inline> {
        let mut line = self.line(pieces);
        for inline in &mut line {
            if let Inline::Text { marks, .. } = inline
                && !marks.contains(&Mark::Italic)
            {
                marks.push(Mark::Italic);
            }
        }
        line
    }

    fn linked(&mut self, part: &[Piece], target: &Arc<LinkTarget>, line: &mut Vec<Inline>) {
        match self.leads(part, target) {
            Leads::Title(link) => {
                self.budget.add_nodes(1);
                line.push(link);
            }
            Leads::To(href) => self.pieces(part, Some(&href), line),
            Leads::Nowhere { says } => {
                self.pieces(part, None, line);
                if let Some(says) = says {
                    self.text(&says, Vec::new(), line);
                }
            }
        }
    }

    fn leads(&mut self, part: &[Piece], target: &Arc<LinkTarget>) -> Leads {
        let nowhere = Leads::Nowhere { says: None };
        match target.as_ref() {
            LinkTarget::Note { note, text } => {
                let Some(page_id) = self.notes.page(note) else {
                    let said = part_text(part);
                    self.tally.tell(ImportWarning::LinkUnresolved, &said, 1);
                    return nowhere;
                };
                // Whatever Trilium says about it: other words than the title must not get lost.
                let is_title = *text == NoteLinkText::Title
                    && self.notes.title(note).as_ref() == Some(&title_of(part));
                if is_title && has_marks(part) {
                    self.tally.once(ImportWarning::FormattingLost);
                }
                match is_title {
                    true => Leads::Title(Inline::PageLink { page_id }),
                    false => Leads::To(LinkHref::page(page_id)),
                }
            }
            LinkTarget::File(file) => {
                let id = self.files.entry(&file.entry, &file.name, &mut self.tally);
                id.map_or(nowhere, |id| Leads::To(LinkHref::file(id)))
            }
            LinkTarget::External(url) => web_address(url.as_str()).map_or_else(
                || {
                    self.tally
                        .tell(ImportWarning::AddressAsText, url.as_str(), 1);
                    let is_said = part_text(part).contains(url.as_str());
                    // The parser can repeat a link very often, and all of them share the address.
                    let is_new = self.said.insert(Arc::as_ptr(target));
                    let says = (is_new && !is_said).then(|| format!(" ({url})"));
                    Leads::Nowhere { says }
                },
                Leads::To,
            ),
        }
    }

    fn pieces(&mut self, part: &[Piece], link: Option<&LinkHref>, line: &mut Vec<Inline>) {
        for piece in part {
            match piece {
                Piece::Text(run) => {
                    let mut marks = self.marks(run.marks);
                    marks.extend(link.map(|href| Mark::Link { href: href.clone() }));
                    let text = match marks.contains(&Mark::Math) {
                        true => source_of(&run.text),
                        false => &run.text,
                    };
                    self.text(text, marks, line);
                }
                Piece::HardBreak => self.line_break(line),
            }
        }
    }

    pub(super) fn line_break(&mut self, line: &mut Vec<Inline>) {
        self.budget.add_nodes(1);
        if !self.budget.is_spent() {
            line.push(Inline::LineBreak);
        }
    }

    /// The last place through which text goes: nothing is added to a page that is too large already.
    pub(super) fn text(&mut self, text: &str, marks: Vec<Mark>, line: &mut Vec<Inline>) {
        let marks_take = marks.iter().map(of_mark).sum::<usize>();
        self.budget.add_bytes(text.len() + marks_take);
        self.budget
            .add_nodes(text.bytes().filter(|byte| *byte == b'\n').count());
        if self.budget.is_spent() {
            return;
        }
        for (index, text) in text.split('\n').enumerate() {
            if index > 0 {
                line.push(Inline::LineBreak);
            }
            if !text.is_empty() {
                line.push(Inline::Text {
                    text: text.to_owned(),
                    marks: marks.clone(),
                });
            }
        }
    }

    fn marks(&mut self, marks: Marks) -> Vec<Mark> {
        let (mut text, mut background) = (None, None);
        let mut colors = 0;
        let mut plain: Vec<Mark> = Vec::new();
        for mark in marks.iter() {
            match mark {
                Look::Bold => plain.push(Mark::Bold),
                Look::Italic => plain.push(Mark::Italic),
                Look::Underline => plain.push(Mark::Underline),
                Look::Strike => plain.push(Mark::Strike),
                Look::Code => plain.push(Mark::Code),
                Look::Math => plain.push(Mark::Math),
                Look::Color(color) => (text, colors) = (nearest(color), colors + 1),
                Look::Background(color) => (background, colors) = (nearest(color), colors + 1),
            }
        }
        self.tally.add(ImportWarning::ColorChanged, colors);
        if text.is_some() || background.is_some() {
            plain.push(Mark::Color { text, background });
        }
        plain
    }

    /// A link on a line of its own, with the words that belong to its target.
    pub(super) fn link_line(&mut self, target: &Arc<LinkTarget>) -> Vec<Inline> {
        let text = match target.as_ref() {
            LinkTarget::Note { note, .. } => {
                let title = self.notes.title(note);
                title.map_or_else(|| note.to_string(), |it| it.as_str().to_owned())
            }
            LinkTarget::File(file) => file.name.clone(),
            LinkTarget::External(url) => url.to_string(),
        };
        self.line(&[Piece::Text(TextRun {
            text,
            marks: Marks::default(),
            link: Some(Arc::clone(target)),
        })])
    }
}

fn has_marks(part: &[Piece]) -> bool {
    part.iter().any(|piece| match piece {
        Piece::Text(run) => run.marks != Marks::default(),
        Piece::HardBreak => false,
    })
}

fn part_text(part: &[Piece]) -> String {
    let texts = part.iter().map(|piece| match piece {
        Piece::Text(run) => run.text.as_str(),
        Piece::HardBreak => "\n",
    });
    texts.collect()
}

fn title_of(part: &[Piece]) -> PageTitle {
    PageTitle::nearest(&part_text(part))
}
