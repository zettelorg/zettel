//! Which characters of the Markdown of a page are written with several.

use std::ops::Range;

use pulldown_cmark::{Event, Tag, TagEnd};

use super::parse::parser;
use crate::words::{Layers, character};

/// The stretches of a page that each stand for one character, such as `\*` and `&lt;`, in their order. Whoever changes
/// a part of one changes what the rest of it says.
///
/// In code a backslash and a `&` are what they are, so there are none, but for the `\|` in a table. In the line of a
/// toggle, code is not told from other text: a doubt there costs whoever names it one more call. That line is the one
/// place where a character is written twice, as `&amp;lt;`. Anywhere else that says `&lt;` in four.
#[derive(Debug, Default)]
pub(super) struct Signs(Vec<Range<usize>>);

/// What changes in a text about how its characters are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Turn {
    IntoTable,
    OutOfTable,
    /// All of it is code.
    Code,
    /// All of it is HTML, which is the line of a toggle.
    Html,
    None,
}

impl Turn {
    fn of(event: &Event<'_>) -> Self {
        if matches!(event, Event::Start(Tag::Table(_))) {
            Self::IntoTable
        } else if matches!(event, Event::End(TagEnd::Table)) {
            Self::OutOfTable
        } else if matches!(event, Event::Start(Tag::CodeBlock(_)) | Event::Code(_)) {
            Self::Code
        } else if matches!(event, Event::Start(Tag::HtmlBlock)) {
            Self::Html
        } else {
            Self::None
        }
    }
}

impl Signs {
    pub(super) fn of(markdown: &str) -> Self {
        let mut signs = Self::default();
        let mut is_in_table = false;
        let mut end = 0;
        for (event, source) in parser(markdown).into_offset_iter() {
            match Turn::of(&event) {
                Turn::IntoTable => is_in_table = true,
                Turn::OutOfTable => is_in_table = false,
                Turn::Code => {
                    signs.add_text(markdown, end..source.start, Layers::Markdown);
                    if is_in_table {
                        signs.add_bars(markdown, &source);
                    }
                    end = source.end;
                }
                Turn::Html => {
                    signs.add_text(markdown, end..source.start, Layers::Markdown);
                    signs.add_text(markdown, source.clone(), Layers::Html);
                    end = source.end;
                }
                Turn::None => {}
            }
        }
        signs.add_text(markdown, end..markdown.len(), Layers::Markdown);
        signs
    }

    fn add_text(&mut self, markdown: &str, text: Range<usize>, layers: Layers) {
        let mut at = text.start;
        while let Some(rest) = markdown.get(at..text.end)
            && let Some((_, len)) = character(rest, layers)
        {
            if rest.chars().next().is_some_and(|c| c.len_utf8() < len) {
                self.0.push(at..at + len);
            }
            at += len;
        }
    }

    fn add_bars(&mut self, markdown: &str, code: &Range<usize>) {
        let bars = markdown.get(code.clone()).unwrap_or_default();
        let bars = bars.match_indices("\\|");
        self.0
            .extend(bars.map(|(at, bar)| code.start + at..code.start + at + bar.len()));
    }

    /// The one that goes on both before and after this place.
    fn around(&self, at: usize) -> Option<&Range<usize>> {
        let next = self.0.partition_point(|sign| sign.end <= at);
        self.0.get(next).filter(|sign| sign.start < at)
    }

    /// Whether a stretch has all of each that it has a part of.
    pub(super) fn are_whole_in(&self, stretch: &Range<usize>) -> bool {
        self.cut_by(stretch).is_none()
    }

    /// The first one that the stretch has only a part of.
    pub(super) fn cut_by(&self, stretch: &Range<usize>) -> Option<Range<usize>> {
        let cut = self.around(stretch.start);
        cut.or_else(|| self.around(stretch.end)).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signs(markdown: &str) -> Vec<&str> {
        let signs = Signs::of(markdown).0.into_iter();
        signs.map(|sign| &markdown[sign]).collect()
    }

    #[test]
    fn a_character_that_is_written_with_several_is_one() {
        assert_eq!(
            signs("5 \\* 3 &lt; &#32;\\\\\\*\\\nb & c"),
            ["\\*", "&lt;", "&#32;", "\\\\", "\\*", "\\\n"]
        );
        // The line of a toggle is written as HTML once more.
        assert_eq!(
            signs("<details><summary>a &amp;lt; b</summary>\n\n</details>\n"),
            ["&amp;lt;"]
        );
        // As text that says `&lt;`, there and in a paragraph.
        assert_eq!(
            signs("<details><summary>&amp;amp;lt;</summary>\n\n&amp;lt; \\&amp;\n\n</details>\n"),
            ["&amp;amp;", "&amp;", "\\&"]
        );
    }

    #[test]
    fn in_code_there_is_none_but_for_the_bar_in_a_table() {
        assert_eq!(
            signs("\\* `\\* &lt;` \\_\n\n> ```\n> \\*\n> &lt;\n> ```\n\n\\~\n"),
            ["\\*", "\\_", "\\~"]
        );
        assert_eq!(
            signs("| `a\\|b\\*` \\* |\n| --- |\n\n`a\\|b`\n"),
            ["\\|", "\\*"]
        );
    }

    #[test]
    fn a_stretch_with_a_part_of_one_is_not_whole() {
        let signs = Signs::of("a \\* &lt; b");
        assert!(signs.are_whole_in(&(2..4)));
        assert!(signs.are_whole_in(&(0..11)));
        assert!(!signs.are_whole_in(&(3..5)));
        assert!(!signs.are_whole_in(&(0..3)));
        assert_eq!(signs.cut_by(&(3..7)), Some(2..4));
        assert_eq!(signs.cut_by(&(2..7)), Some(5..9));
        assert_eq!(signs.cut_by(&(0..2)), None);
    }
}
