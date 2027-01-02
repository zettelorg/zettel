//! Lines of text in their one form: the same line is the same pieces, whoever wrote it and in whatever pieces.
//!
//! It is here, with the types of a line, because a type that is a line reads itself by it: the text of a page,
//! which `zettel-doc` reads and writes, and what a comment says.

use std::borrow::Cow;
use std::mem::discriminant;

use crate::{Inline, Mark, WIRE_LIMITS};

/// Puts a line together from pieces in any form.
#[derive(Debug, Default)]
pub struct Line {
    inlines: Vec<Inline>,
    /// Whether the text before this ended with a carriage return, which is a line break already.
    after_return: bool,
}

impl Line {
    /// The pieces that were put in, as one line.
    #[must_use]
    pub fn finish(self) -> Vec<Inline> {
        self.inlines
    }

    /// Adds text, with line breaks where it has them. `marks` have to be in [`canonical_marks`].
    ///
    /// The pieces of one text read as the whole text does: a carriage return at the end of one and a line feed
    /// at the start of the next are one end of a line, as they are where no mark cuts the text between them.
    pub fn push_text(&mut self, text: &str, marks: &[Mark]) {
        let text = without_nul(text);
        let Some(last) = text.chars().next_back() else {
            return;
        };
        let rest = match self.after_return {
            true => text.strip_prefix('\n').unwrap_or(&text),
            false => &text,
        };
        self.after_return = last == '\r';
        for (index, piece) in line_feeds(rest).split('\n').enumerate() {
            if index > 0 {
                self.inlines.push(Inline::LineBreak);
            }
            self.push_piece(piece, marks);
        }
    }

    fn push_piece(&mut self, piece: &str, marks: &[Mark]) {
        if piece.is_empty() {
            return;
        }
        if let Some(Inline::Text { text, marks: last }) = self.inlines.last_mut()
            && last == marks
        {
            text.push_str(piece);
            return;
        }
        self.inlines.push(Inline::Text {
            text: piece.to_owned(),
            marks: marks.to_vec(),
        });
    }

    /// Adds a piece in any form.
    pub fn push(&mut self, inline: Inline) {
        match inline {
            Inline::Text { text, marks } => self.push_text(&text, &canonical_marks(marks)),
            Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => {
                self.after_return = false;
                self.inlines.push(inline);
            }
        }
    }
}

/// The line in its one form: neighbouring pieces of text with the same marks are one piece, and the marks of
/// each are in their one order, each kind once. Whoever takes marks off a line calls this afterwards, and
/// nobody can tell from its pieces where they were.
#[must_use]
pub fn canonical_line(inlines: &[Inline]) -> Vec<Inline> {
    let mut line = Line::default();
    for inline in inlines {
        line.push(inline.clone());
    }
    line.finish()
}

/// In order, and each kind once, except comments. A colour that colours nothing is none.
///
/// Of comments there are as many as may lie on one letter, and of more the first by the ids of their threads,
/// which are the same for every reader. Only a document that somebody wrote by hand has more, and with this
/// no piece of a line is larger than its text and a fixed number of marks.
#[must_use]
pub fn canonical_marks(mut marks: Vec<Mark>) -> Vec<Mark> {
    const NO_COLOR: Mark = Mark::Color {
        text: None,
        background: None,
    };
    let is_comment = |mark: &Mark| matches!(mark, Mark::Comment { .. });
    marks.retain(|mark| *mark != NO_COLOR);
    if marks.contains(&Mark::Math) {
        marks.retain(|mark| *mark != Mark::Code);
    }
    marks.sort();
    marks.dedup_by(|next, kept| {
        next == kept || discriminant(next) == discriminant(kept) && !is_comment(next)
    });
    let mut comments = 0..WIRE_LIMITS.comment_overlap;
    marks.retain(|mark| !is_comment(mark) || comments.next().is_some());
    marks
}

/// Without NUL, and with `\n` as the only end of a line.
#[must_use]
pub fn clean(text: &str) -> Cow<'_, str> {
    match without_nul(text) {
        Cow::Borrowed(text) => line_feeds(text),
        Cow::Owned(text) => Cow::Owned(line_feeds(&text).into_owned()),
    }
}

fn without_nul(text: &str) -> Cow<'_, str> {
    match text.contains('\0') {
        true => Cow::Owned(text.replace('\0', "")),
        false => Cow::Borrowed(text),
    }
}

/// With `\n` for each end of a line, however it is written.
pub(crate) fn line_feeds(text: &str) -> Cow<'_, str> {
    match text.contains('\r') {
        true => Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n")),
        false => Cow::Borrowed(text),
    }
}

/// The same on one line: a space where a line ended.
#[must_use]
pub fn single_line(text: &str) -> String {
    clean(text).replace('\n', " ")
}
