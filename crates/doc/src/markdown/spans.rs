//! Writes a line of text with its marks.

use zettel_api::{Inline, LinkHref, LinkTarget, Mark, PageId};

use super::escape::{Position, push_address, push_code, push_text};
use super::formula::FORMULA;
use super::merge::loss_of;
use super::names::Book;
use super::{Losses, SEPARATOR, USER};
use crate::blocks::{Line, OneLink, whole_formulas};

/// Where a line is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// In a paragraph, which can go on in the next line.
    Paragraph,
    /// In a heading or in HTML, which end with the line.
    OneLine,
    Cell,
}

/// The line, empty if there is nothing in it.
pub(super) fn line(inlines: &[Inline], place: Place, book: Book<'_>, lost: &mut Losses) -> String {
    write(inlines, place, None, book, lost)
}

/// A paragraph that is one link to another site, with the word behind the address that says as what the
/// page shows it. The words of the link stay what they are.
pub(super) fn titled(link: &OneLink<'_>, title: &str, book: Book<'_>, lost: &mut Losses) -> String {
    write(link.line(), Place::Paragraph, Some(title), book, lost)
}

fn write(
    inlines: &[Inline],
    place: Place,
    title: Option<&str>,
    book: Book<'_>,
    lost: &mut Losses,
) -> String {
    let inlines = expressible(inlines, lost);
    let only_breaks = inlines.iter().all(|inline| *inline == Inline::LineBreak);
    if only_breaks && !inlines.is_empty() {
        return "<br>".repeat(inlines.len() + 1);
    }
    let pieces: Vec<Piece<'_>> = inlines.iter().map(Piece::of).collect();
    let mut writer = Writer {
        out: String::new(),
        after_mark: false,
        place,
        title,
        book,
    };
    for index in 0..pieces.len() {
        let before = index.checked_sub(1).and_then(|before| pieces.get(before));
        if let Some(piece) = pieces.get(index) {
            writer.piece(before, piece, pieces.get(index + 1));
        }
    }
    writer.out
}

/// The line without the marks that Markdown does not have. A mark on a part of a formula is one of them, and no loss
/// that anybody is told of: nobody sees it.
pub(super) fn expressible(inlines: &[Inline], lost: &mut Losses) -> Vec<Inline> {
    let mut line = Line::default();
    for inline in inlines {
        let mut inline = inline.clone();
        if let Inline::Text { marks, .. } = &mut inline {
            lost.extend(marks.iter().filter_map(loss_of));
            marks.retain(|mark| loss_of(mark).is_none());
        }
        line.push(inline);
    }
    whole_formulas(line.finish())
}

/// A mark that is written around text. From the outside to the inside.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Wrapper<'a> {
    Link(&'a LinkHref),
    Bold,
    Italic,
    Underline,
    Strike,
}

impl Wrapper<'_> {
    fn open(self) -> &'static str {
        match self {
            Self::Link(_) => "[",
            Self::Bold => "**",
            Self::Italic => "_",
            Self::Underline => "<u>",
            Self::Strike => "~~",
        }
    }

    /// `title` is what stands behind the address of a link to another site, in quotes.
    fn close(self, book: Book<'_>, title: Option<&str>) -> String {
        match self {
            Self::Link(href) => {
                let mut close = String::new();
                let (address, title) = match href.target() {
                    LinkTarget::Page(page) => {
                        close.push_str(SEPARATOR);
                        (book.places.page(page), None)
                    }
                    LinkTarget::File(file) => (book.places.file(file), None),
                    LinkTarget::Web(address) => (address.to_owned(), title),
                };
                close.push_str("](");
                push_address(&mut close, &address);
                if let Some(title) = title {
                    close.push_str(&format!(" \"{title}\""));
                }
                close.push(')');
                close
            }
            Self::Underline => "</u>".to_owned(),
            Self::Bold | Self::Italic | Self::Strike => self.open().to_owned(),
        }
    }

    /// Whether it depends on the characters around it if this is the beginning or the end of
    /// something, and what `inside` has to be for it to work after or before a word.
    fn needs_edge(self, inside: Option<char>) -> bool {
        match self {
            Self::Link(_) | Self::Underline => false,
            Self::Bold | Self::Strike => !inside.is_some_and(char::is_alphanumeric),
            Self::Italic => true,
        }
    }
}

struct Piece<'a> {
    inline: &'a Inline,
    wrappers: Vec<Wrapper<'a>>,
    is_code: bool,
    is_formula: bool,
}

impl<'a> Piece<'a> {
    fn of(inline: &'a Inline) -> Self {
        let marks = match inline {
            Inline::Text { marks, .. } => marks.as_slice(),
            Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => &[],
        };
        let wrapper = |mark: &'a Mark| match mark {
            Mark::Bold => Some(Wrapper::Bold),
            Mark::Italic => Some(Wrapper::Italic),
            Mark::Underline => Some(Wrapper::Underline),
            Mark::Strike => Some(Wrapper::Strike),
            Mark::Link { href } => Some(Wrapper::Link(href)),
            Mark::Code | Mark::Math | Mark::Color { .. } | Mark::Comment { .. } => None,
        };
        let mut wrappers: Vec<_> = marks.iter().filter_map(wrapper).collect();
        wrappers.sort();
        Self {
            inline,
            wrappers,
            is_code: marks.contains(&Mark::Code),
            is_formula: marks.contains(&Mark::Math),
        }
    }

    /// How many wrappers go on from this piece to the next.
    fn shared(&self, next: Option<&Self>) -> usize {
        let next = next.map_or(&[][..], |next| &next.wrappers);
        let pairs = self.wrappers.iter().zip(next);
        pairs.take_while(|(a, b)| a == b).count()
    }

    fn is_break(piece: Option<&Self>) -> bool {
        piece.is_none_or(|piece| *piece.inline == Inline::LineBreak)
    }
}

struct Writer<'a> {
    out: String,
    /// The last thing in `out` is the end of a mark that would not be one if a word came next.
    after_mark: bool,
    place: Place,
    /// What stands behind the address of each link to another site.
    title: Option<&'a str>,
    book: Book<'a>,
}

impl Writer<'_> {
    fn piece(&mut self, before: Option<&Piece<'_>>, piece: &Piece<'_>, after: Option<&Piece<'_>>) {
        let opened = before.map_or(0, |before| before.shared(Some(piece)));
        let kept = piece.shared(after);
        let position = Position {
            starts_line: Piece::is_break(before) && piece.wrappers.is_empty(),
            guard_start: Piece::is_break(before) || opened < piece.wrappers.len(),
            guard_end: Piece::is_break(after) || kept < piece.wrappers.len(),
        };
        let body = self.body(
            piece,
            position,
            Piece::is_break(before) || Piece::is_break(after),
        );
        // Code between two `$` would be read as a formula.
        if piece.is_code && self.out.ends_with(FORMULA) {
            self.out.push_str(SEPARATOR);
        }
        self.open(piece.wrappers.get(opened..).unwrap_or_default(), &body);
        self.push(&body);
        for wrapper in piece.wrappers.iter().skip(kept).rev() {
            let needs_edge = wrapper.needs_edge(self.out.chars().next_back());
            self.push(&wrapper.close(self.book, self.title));
            self.after_mark = needs_edge;
        }
    }

    fn open(&mut self, wrappers: &[Wrapper<'_>], body: &str) {
        let Some((first, rest)) = wrappers.split_first() else {
            return;
        };
        let inside: String = rest.iter().map(|wrapper| wrapper.open()).collect();
        let next = inside.chars().chain(body.chars()).next();
        let is_after_word = self.out.chars().next_back().is_some_and(is_word);
        if is_after_word && first.needs_edge(next) {
            self.out.push_str(SEPARATOR);
        }
        self.push(first.open());
        self.push(&inside);
    }

    /// Adds something, away from a mark that has just ended if it needs that.
    fn push(&mut self, next: &str) {
        let needs_edge = std::mem::take(&mut self.after_mark);
        if needs_edge && next.chars().next().is_some_and(is_word) {
            self.out.push_str(SEPARATOR);
        }
        self.out.push_str(next);
    }

    /// Code, and the source of a formula, which is code between two signs.
    fn push_source(&self, body: &mut String, piece: &Piece<'_>, text: &str) {
        let is_in_link = matches!(piece.wrappers.first(), Some(Wrapper::Link(_)));
        let parts = if is_in_link { apart(text) } else { vec![text] };
        let sign = piece.is_formula.then_some(FORMULA);
        for (index, part) in parts.into_iter().enumerate() {
            if index > 0 {
                body.push_str(SEPARATOR);
            }
            body.extend(sign);
            push_code(body, part, self.place == Place::Cell);
            body.extend(sign);
        }
    }

    fn body(&self, piece: &Piece<'_>, position: Position, at_break: bool) -> String {
        let mut body = String::new();
        match piece.inline {
            Inline::Text { text, .. } if piece.is_code || piece.is_formula => {
                self.push_source(&mut body, piece, text);
            }
            Inline::Text { text, .. } => push_text(&mut body, text, position),
            // A `\` at the end of a line needs something before it, and something in the next line.
            Inline::LineBreak if self.place == Place::Paragraph && !at_break => {
                body.push_str("\\\n");
            }
            Inline::LineBreak => body.push_str("<br>"),
            Inline::Mention { user_id, .. } => {
                body.push_str("[@");
                push_text(
                    &mut body,
                    self.book.names.person(*user_id),
                    Position::INSIDE,
                );
                body.push_str(&format!("]({USER}{})", user_id.0));
            }
            Inline::PageLink { page_id } => {
                body.push_str(&page_link(*page_id, None, self.book));
            }
        }
        body
    }
}

/// `[…]:` at the beginning of a paragraph defines an address, even if the `]` is inside of code, where
/// nothing can be escaped. So the two characters are kept apart.
fn apart(code: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut rest = code;
    while let Some((before, _)) = rest.split_once("]:") {
        let (part, after) = rest.split_at(before.len() + 1);
        parts.push(part);
        rest = after;
    }
    parts.push(rest);
    parts
}

/// Everything but white space and ASCII punctuation: with either of those outside, a mark can begin
/// or end.
fn is_word(c: char) -> bool {
    !c.is_whitespace() && !c.is_ascii_punctuation()
}

/// A link to a page with its title.
/// `title` is what stands behind the address, a word of ours.
pub(super) fn page_link(page_id: PageId, title: Option<&str>, book: Book<'_>) -> String {
    let mut link = String::from("[");
    push_text(&mut link, book.names.page(page_id), Position::INSIDE);
    link.push_str("](");
    push_address(&mut link, &book.places.page(page_id));
    if let Some(title) = title {
        link.push_str(" \"");
        link.push_str(title);
        link.push('"');
    }
    link.push(')');
    link
}
