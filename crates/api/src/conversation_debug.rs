//! How an answer of the assistant prints itself with `Debug`: its shape and how long it is, and none of its
//! text.
//!
//! An answer says what is on pages, and the words of a search are a model's, which can be text of a page as
//! well. Whatever prints one of these types into a log, by itself or as a part of something else, prints
//! no word of either.

use std::fmt;

use crate::{AiBlock, AiContent, AiInline, AiLookup, AiPage, AiTableCell, AiTableRow, AiTurn};

fn chars_of(line: &[AiInline]) -> usize {
    let chars = line.iter().map(|piece| match piece {
        AiInline::Text { text, marks: _ } => text.chars().count(),
        AiInline::LineBreak | AiInline::Cite { .. } => 0,
    });
    chars.sum()
}

impl AiTableCell {
    fn chars(&self) -> usize {
        chars_of(&self.text)
    }
}

impl AiTableRow {
    fn chars(&self) -> usize {
        self.cells.iter().map(AiTableCell::chars).sum()
    }
}

impl AiContent {
    /// What kind of block it is, and how many characters it shows.
    fn shape(&self) -> (&'static str, usize) {
        match self {
            Self::Paragraph { text } => ("Paragraph", chars_of(text)),
            Self::Heading { level: _, text } => ("Heading", chars_of(text)),
            Self::Bulleted { text } => ("Bulleted", chars_of(text)),
            Self::Numbered { start: _, text } => ("Numbered", chars_of(text)),
            Self::Todo { state: _, text } => ("Todo", chars_of(text)),
            Self::Quote { text } => ("Quote", chars_of(text)),
            Self::Code { language: _, text } => ("Code", text.chars().count()),
            Self::Divider => ("Divider", 0),
            Self::Table { rows } => ("Table", rows.iter().map(AiTableRow::chars).sum()),
        }
    }
}

impl fmt::Debug for AiPage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Readable { id, .. } => f.debug_struct("Readable").field("id", id).finish(),
            Self::Hidden => f.write_str("Hidden"),
        }
    }
}

impl fmt::Debug for AiLookup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Search { words } => {
                let mut shown = f.debug_struct("Search");
                shown
                    .field("chars", &words.as_str().chars().count())
                    .finish()
            }
            Self::Page { page } => f.debug_struct("Page").field("page", page).finish(),
            Self::Spaces => f.write_str("Spaces"),
            Self::Tags => f.write_str("Tags"),
            Self::Recent => f.write_str("Recent"),
        }
    }
}

impl fmt::Debug for AiInline {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text { text, marks } => {
                let mut shown = f.debug_struct("Text");
                shown.field("chars", &text.chars().count());
                shown.field("marks", marks).finish()
            }
            Self::LineBreak => f.write_str("LineBreak"),
            Self::Cite { number } => f.debug_struct("Cite").field("number", number).finish(),
        }
    }
}

impl fmt::Debug for AiTableCell {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = f.debug_struct("AiTableCell");
        shown
            .field("kind", &self.kind)
            .field("chars", &self.chars());
        shown.finish()
    }
}

impl fmt::Debug for AiTableRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = f.debug_struct("AiTableRow");
        shown
            .field("cells", &self.cells.len())
            .field("chars", &self.chars());
        shown.finish()
    }
}

impl fmt::Debug for AiContent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (kind, chars) = self.shape();
        f.debug_struct(kind).field("chars", &chars).finish()
    }
}

impl fmt::Debug for AiBlock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = f.debug_struct("AiBlock");
        shown
            .field("indent", &self.indent)
            .field("content", &self.content);
        shown.finish()
    }
}

impl fmt::Debug for AiTurn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = f.debug_struct("AiTurn");
        shown
            .field("id", &self.id)
            .field("question", &self.question);
        shown
            .field("answer", &self.answer)
            .field("state", &self.state);
        shown.field("standing", &self.standing);
        // A source has the title of its page, and what was looked up has the words of the model.
        shown.field("sources", &self.sources.len());
        shown.field("looked_up", &self.looked_up.len());
        shown
            .field("model", &self.model)
            .field("started_at", &self.started_at);
        shown.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AiMark, AiSource, AiTurnId, AiTurnStanding, AiTurnState, CellKind, CellSpan, Indent,
        PageId, Timestamp,
    };

    fn text(text: &str, marks: &[AiMark]) -> AiInline {
        AiInline::Text {
            text: text.to_owned(),
            marks: marks.to_vec(),
        }
    }

    fn block(content: AiContent) -> AiBlock {
        AiBlock {
            indent: Indent::MIN,
            content,
        }
    }

    #[test]
    fn nothing_that_an_answer_says_is_printed_with_it() {
        let cell = AiTableCell {
            kind: CellKind::Data,
            columns: CellSpan::MIN,
            rows: CellSpan::MIN,
            text: vec![text("hidden cell", &[])],
        };
        let line = vec![
            text("The hidden key is under the mat", &[AiMark::Bold]),
            AiInline::Cite { number: 1 },
        ];
        let answer = vec![
            block(AiContent::Paragraph { text: line }),
            block(AiContent::Code {
                language: None,
                text: "hidden = 4711".to_owned(),
            }),
            block(AiContent::Table {
                rows: vec![AiTableRow { cells: vec![cell] }],
            }),
        ];
        let turn = AiTurn {
            // Not a random one: its digits are printed, and the text that is looked for has digits.
            id: AiTurnId(uuid::Uuid::nil()),
            question: "Where is the hidden key?".to_owned().try_into().unwrap(),
            answer,
            state: AiTurnState::Done,
            standing: AiTurnStanding::Kept,
            sources: vec![AiSource {
                number: 1,
                page: AiPage::Hidden,
                from_earlier: false,
            }],
            looked_up: vec![AiLookup::Search {
                words: "hidden key".to_owned().try_into().unwrap(),
            }],
            model: "made-up-large".to_owned().try_into().unwrap(),
            started_at: Timestamp::from(time::OffsetDateTime::UNIX_EPOCH),
        };
        let printed = format!("{turn:?} {:?} {:#?}", turn.answer, turn.answer[2].content);
        for never in ["hidden", "4711", "mat", "Where"] {
            assert!(!printed.contains(never), "{never} in {printed}");
        }
        // What is left says what there is.
        assert!(printed.contains("Paragraph { chars: 31 }"), "{printed}");
        assert!(printed.contains("Code { chars: 13 }"), "{printed}");
        assert!(printed.contains("Table { chars: 11 }"), "{printed}");
        assert!(printed.contains("sources: 1, looked_up: 1"), "{printed}");
        // Nor is the title of a page that it rests on, or what a model searched for.
        let page = AiPage::Readable {
            id: PageId::generate(),
            title: "The hidden page".to_owned().try_into().unwrap(),
            icon: None,
        };
        let source = AiSource {
            number: 2,
            page: page.clone(),
            from_earlier: true,
        };
        let read = AiLookup::Page { page };
        let printed = format!("{source:?} {read:?} {:?}", turn.looked_up);
        assert!(!printed.contains("idden"), "{printed}");
        assert!(printed.contains("[Search { chars: 10 }]"), "{printed}");
        let piece = text("hidden", &[AiMark::Italic]);
        assert_eq!(format!("{piece:?}"), "Text { chars: 6, marks: [Italic] }");
        let AiContent::Table { rows } = &turn.answer[2].content else {
            panic!("the third block is the table");
        };
        let (row, cell) = (&rows[0], &rows[0].cells[0]);
        assert_eq!(format!("{row:?}"), "AiTableRow { cells: 1, chars: 11 }");
        assert_eq!(format!("{cell:?}"), "AiTableCell { kind: Data, chars: 11 }");
    }
}
