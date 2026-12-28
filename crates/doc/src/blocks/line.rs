//! Lines of text in their one form.

use std::borrow::Cow;
use std::mem::discriminant;

use zettel_api::{Inline, Mark};

/// Puts a line together from pieces in any form.
#[derive(Debug, Default)]
pub(crate) struct Line(Vec<Inline>);

impl Line {
    pub(crate) fn finish(self) -> Vec<Inline> {
        self.0
    }

    /// Adds text, with line breaks where it has them. `marks` have to be in [`canonical_marks`].
    pub(crate) fn push_text(&mut self, text: &str, marks: &[Mark]) {
        for (index, piece) in clean(text).split('\n').enumerate() {
            if index > 0 {
                self.0.push(Inline::LineBreak);
            }
            self.push_piece(piece, marks);
        }
    }

    fn push_piece(&mut self, piece: &str, marks: &[Mark]) {
        if piece.is_empty() {
            return;
        }
        if let Some(Inline::Text { text, marks: last }) = self.0.last_mut()
            && last == marks
        {
            text.push_str(piece);
            return;
        }
        self.0.push(Inline::Text {
            text: piece.to_owned(),
            marks: marks.to_vec(),
        });
    }

    pub(crate) fn push(&mut self, inline: Inline) {
        match inline {
            Inline::Text { text, marks } => self.push_text(&text, &canonical_marks(marks)),
            Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => {
                self.0.push(inline);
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
pub(crate) fn canonical_marks(mut marks: Vec<Mark>) -> Vec<Mark> {
    const NO_COLOR: Mark = Mark::Color {
        text: None,
        background: None,
    };
    marks.retain(|mark| *mark != NO_COLOR);
    marks.sort();
    marks.dedup_by(|next, kept| {
        next == kept
            || discriminant(next) == discriminant(kept) && !matches!(next, Mark::Comment { .. })
    });
    marks
}

/// Without NUL, and with `\n` as the only end of a line.
pub(crate) fn clean(text: &str) -> Cow<'_, str> {
    if !text.contains(['\0', '\r']) {
        return Cow::Borrowed(text);
    }
    let text = text.replace('\0', "").replace("\r\n", "\n");
    Cow::Owned(text.replace('\r', "\n"))
}

pub(crate) fn single_line(text: &str) -> String {
    clean(text).replace('\n', " ")
}
