//! The answer of a model as a screen may show it.
//!
//! A model writes Markdown, and it writes it after reading pages that anybody may have written. A page can tell
//! it to put what it has read into the address of a picture or a link: a screen that fetched the picture, or a
//! person who followed the link, would carry that text to whoever wrote the page. So the Markdown never goes
//! to a screen. It is read here, by the reader that pages have, and what is sent is [`AiBlock`], which has no
//! place for an address: of a link the text is left with the address as characters behind it, of a picture its
//! description, and a page is only ever named by the number that the server gave it. Nor has it a place for
//! HTML that is shown: what a model wrote as an HTML block is its source, as code.
//!
//! Every kind of block, mark and piece of a line is decided about here by itself, so a new one is nothing in an
//! answer until somebody has thought about it.
//!
//! The reader makes a character of what was written as `&#x202e;`. So what no answer keeps
//! ([`kept_of_answer`]) is left out here once more, behind the reader, wherever text is put into an answer.

use zettel_api::{
    AiBlock, AiContent, AiInline, AiMark, AiTableCell, AiTableRow, Block, BlockContent,
    CodeLanguage, Indent, Inline, LinkHref, LinkTarget, Mark, PageId, TableCell, TableRow,
    kept_of_answer,
};
use zettel_doc::markdown::{Names, parse};

/// How the model names a page that it was given: `[[s3]]` for the one with the number 3, and `[[s1, s2]]` for two.
const CITE_OPEN: &str = "[[s";
const CITE_CLOSE: &str = "]]";

/// The numbers in a mark, and what is behind it. `after` begins behind its `[[s`. `None` if it is something else.
fn cited(after: &str) -> Option<(Vec<u32>, &str)> {
    let (inside, behind) = after.split_once(CITE_CLOSE)?;
    let numbers = inside.split(',').enumerate().map(|(place, one)| {
        let one = one.trim();
        let digits = if place == 0 {
            one
        } else {
            one.trim_start_matches(['[', 's'])
        };
        let is_number = digits.bytes().all(|byte| byte.is_ascii_digit());
        is_number.then(|| digits.parse().ok()).flatten()
    });
    Some((numbers.collect::<Option<_>>()?, behind))
}

/// The pages that a turn rests on, by their numbers.
struct Cited<'a>(&'a [(u32, PageId)]);

impl Cited<'_> {
    fn has(&self, number: u32) -> bool {
        self.0.iter().any(|(known, _)| *known == number)
    }

    fn number_of(&self, page: PageId) -> Option<u32> {
        let found = self.0.iter().find(|(_, known)| *known == page);
        found.map(|(number, _)| *number)
    }

    fn mark(mark: &Mark) -> Option<AiMark> {
        match mark {
            Mark::Bold => Some(AiMark::Bold),
            Mark::Italic => Some(AiMark::Italic),
            Mark::Strike => Some(AiMark::Strike),
            // An answer is drawn as characters, and so is a formula in it.
            Mark::Code | Mark::Math => Some(AiMark::Code),
            Mark::Underline | Mark::Link { .. } | Mark::Color { .. } | Mark::Comment { .. } => None,
        }
    }

    /// `text` with every `[[s3]]` in it as what it says. A number that names none of the pages is left out: the
    /// model made it up.
    fn with_cites(&self, text: &str, marks: &[AiMark], line: &mut Line) {
        let mut rest = text;
        while let Some(open) = rest.find(CITE_OPEN) {
            let after = &rest[open + CITE_OPEN.len()..];
            let Some((numbers, behind)) = cited(after) else {
                // Not a mark: the characters stay, and the search goes on behind them.
                let kept = open + CITE_OPEN.len();
                line.text(&rest[..kept], marks);
                rest = &rest[kept..];
                continue;
            };
            line.text(&rest[..open], marks);
            let known = numbers.into_iter().filter(|number| self.has(*number));
            line.0.extend(known.map(|number| AiInline::Cite { number }));
            rest = behind;
        }
        line.text(rest, marks);
    }

    /// What is left of a link when its text is done: where it led, if that was a page of the answer or
    /// somewhere else.
    fn after_link(&self, href: &LinkHref, shown: &str, line: &mut Line) {
        match href.target() {
            LinkTarget::Page(page) => line.0.extend(self.cite(page)),
            LinkTarget::File(_) => {}
            LinkTarget::Web(address) if shown.trim() == address => {}
            LinkTarget::Web(address) => line.text(&format!(" ({address})"), &[]),
        }
    }

    fn cite(&self, page: PageId) -> Option<AiInline> {
        let number = self.number_of(page)?;
        Some(AiInline::Cite { number })
    }

    fn line(&self, inlines: Vec<Inline>) -> Vec<AiInline> {
        let mut line = Line(Vec::new());
        // The text of the link that is being read, which can be in several pieces.
        let mut linked: Option<(LinkHref, String)> = None;
        let links = links(&inlines);
        for (inline, href) in inlines.into_iter().zip(links) {
            let ended = linked.take_if(|(before, _)| href.as_ref() != Some(&*before));
            if let Some((before, shown)) = ended {
                self.after_link(&before, &shown, &mut line);
            }
            match inline {
                Inline::Text { text, marks } => {
                    let look: Vec<AiMark> = marks.iter().filter_map(Self::mark).collect();
                    if look.contains(&AiMark::Code) {
                        line.text(&text, &look);
                    } else {
                        self.with_cites(&text, &look, &mut line);
                    }
                    if let Some(href) = href {
                        let (_, shown) = linked.get_or_insert((href, String::new()));
                        shown.push_str(&text);
                    }
                }
                Inline::LineBreak => {
                    line.0.push(AiInline::LineBreak);
                    linked.iter_mut().for_each(|(_, shown)| shown.push('\n'));
                }
                // The assistant is told of nobody, so a model that names an account has made it up.
                Inline::Mention { .. } => {}
                Inline::PageLink { page_id } => line.0.extend(self.cite(page_id)),
            }
        }
        if let Some((before, shown)) = linked {
            self.after_link(&before, &shown, &mut line);
        }
        line.0
    }

    fn words(text: String) -> Vec<AiInline> {
        let mut line = Line(Vec::new());
        line.text(&text, &[]);
        line.0
    }

    fn row(&self, row: TableRow) -> AiTableRow {
        let cells = row.cells.into_iter().map(|cell| {
            let TableCell {
                kind,
                columns,
                rows,
                text,
            } = cell;
            AiTableCell {
                kind,
                columns,
                rows,
                text: self.line(text),
            }
        });
        AiTableRow {
            cells: cells.collect(),
        }
    }

    /// `None` for what leaves nothing to show.
    fn content(&self, content: BlockContent) -> Option<AiContent> {
        use {AiContent as A, BlockContent as B};
        let paragraph = |text: Vec<AiInline>| (!text.is_empty()).then_some(A::Paragraph { text });
        Some(match content {
            // A paragraph of which nothing is left, as when all of it was a number that names no page.
            B::Paragraph { text } => return paragraph(self.line(text)),
            // A page shows such a line as a card of the other site or as its player. An answer never does:
            // a model would say which address the server asks, or what is played. It is its line.
            B::LinkPreview { text } | B::Embed { text } => return paragraph(self.line(text)),
            // It stays also then: what was written inside it is one step further in, under it.
            B::Toggle { text } => A::Paragraph {
                text: self.line(text),
            },
            B::Heading { level, text } => A::Heading {
                level,
                text: self.line(text),
            },
            B::Bulleted { text } => A::Bulleted {
                text: self.line(text),
            },
            B::Numbered { start, text } => A::Numbered {
                start,
                text: self.line(text),
            },
            B::Todo { state, text } => A::Todo {
                state,
                text: self.line(text),
            },
            B::Quote { text }
            | B::Callout {
                icon: _,
                color: _,
                text,
            } => A::Quote {
                text: self.line(text),
            },
            // Markdown never says what becomes of long lines.
            B::Code {
                language,
                long_lines: _,
                text,
            } => A::Code {
                language,
                text: kept_of_answer(&text),
            },
            // What a model wrote is never shown as a page would show it. It is its source, as code.
            B::Html { height: _, text } => A::Code {
                language: CodeLanguage::try_from("html".to_owned()).ok(),
                text: kept_of_answer(&text),
            },
            B::Divider => A::Divider,
            // An answer is no page with headings of its own.
            B::Contents => return None,
            // No model can have put a picture or a file on the server. What it calls one is words.
            B::Image {
                file_id: _,
                alt: text,
                width: _,
                align: _,
            }
            | B::File {
                file_id: _,
                name: text,
            }
            | B::Unsupported { name: _, text } => return paragraph(Self::words(text)),
            // Of a database as well: its rows are on its page, and no part of an answer.
            B::PageLink { page_id } | B::Database { page_id, .. } => {
                return paragraph(self.cite(page_id).into_iter().collect());
            }
            B::Table { rows } => A::Table {
                rows: rows.into_iter().map(|row| self.row(row)).collect(),
            },
        })
    }
}

/// The address of the link that each piece is in. A line break is in the link that goes on behind it, however
/// many breaks there are in a row: a link whose text has several lines is one link.
fn links(inlines: &[Inline]) -> Vec<Option<LinkHref>> {
    let mut behind = None;
    let from_the_end = inlines.iter().rev().map(|inline| {
        if !matches!(inline, Inline::LineBreak) {
            behind = link_of(inline);
        }
        behind.cloned()
    });
    let mut links: Vec<Option<LinkHref>> = from_the_end.collect();
    links.reverse();
    links
}

/// The address that a piece of text is a link to.
fn link_of(inline: &Inline) -> Option<&LinkHref> {
    let Inline::Text { marks, .. } = inline else {
        return None;
    };
    marks.iter().find_map(|mark| match mark {
        Mark::Link { href } => Some(href),
        Mark::Bold
        | Mark::Italic
        | Mark::Underline
        | Mark::Strike
        | Mark::Code
        | Mark::Math
        | Mark::Color { .. }
        | Mark::Comment { .. } => None,
    })
}

/// A line that is being put together.
struct Line(Vec<AiInline>);

impl Line {
    /// Adds the characters of `text` that an answer may have. All text of a line comes through here, also the
    /// address behind a link. Two pieces with the same look are one piece.
    fn text(&mut self, text: &str, marks: &[AiMark]) {
        let text = kept_of_answer(text);
        if text.is_empty() {
            return;
        }
        if let Some(AiInline::Text {
            text: before,
            marks: look,
        }) = self.0.last_mut()
            && look == marks
        {
            before.push_str(&text);
            return;
        }
        self.0.push(AiInline::Text {
            text,
            marks: marks.to_vec(),
        });
    }
}

/// What a model wrote, for a screen. `sources` are the pages that the turn rests on, with their numbers.
pub(super) fn as_blocks(answer: &str, sources: &[(u32, PageId)]) -> Vec<AiBlock> {
    let cited = Cited(sources);
    // Nobody is named: a model that writes the address of a page or a person gets no title and no name for it.
    let Ok(parsed) = parse(answer, &Names::default()) else {
        // More blocks than a page may have. It is shown as it was written.
        let text = Cited::words(answer.to_owned());
        let content = AiContent::Paragraph { text };
        return vec![AiBlock {
            indent: Indent::MIN,
            content,
        }];
    };
    let blocks = parsed.blocks.into_iter().filter_map(|block| {
        let Block {
            id: _,
            indent,
            content,
        } = block;
        let content = cited.content(content)?;
        Some(AiBlock { indent, content })
    });
    blocks.collect()
}

#[cfg(test)]
#[path = "answer_tests.rs"]
mod tests;
