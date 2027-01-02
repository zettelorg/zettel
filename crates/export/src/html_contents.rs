//! The list of the headings of a page, for a page that has a block which shows it.

use zettel_api::{Block, BlockContent, HeadingLevel, Inline};
use zettel_doc::blocks::plain;

use crate::html::Html;
use crate::page::PageDoc;

/// The headings of a page in their order, and how many of them are written by now.
#[derive(Debug, Default)]
pub(crate) struct Headings {
    /// Empty if nothing on the page lists them: then none has a name to lead to.
    listed: Vec<(HeadingLevel, String)>,
    written: usize,
}

impl Headings {
    pub(crate) fn of(blocks: &[Block], doc: &PageDoc<'_>) -> Self {
        let is_list = |block: &Block| matches!(block.content, BlockContent::Contents);
        if !blocks.iter().any(is_list) {
            return Self::default();
        }
        let heading = |block: &Block| {
            let BlockContent::Heading { level, text } = &block.content else {
                return None;
            };
            Some((*level, words(text, doc)))
        };
        Self {
            listed: blocks.iter().filter_map(heading).collect(),
            written: 0,
        }
    }

    /// The name of the next heading, which is the one that is written now.
    pub(crate) fn name(&mut self) -> Option<String> {
        let name = (self.written < self.listed.len()).then(|| name(self.written));
        self.written += 1;
        name
    }

    /// Each heading with words, as a link to it, as far in as it is deep.
    pub(crate) fn write(&self, out: &mut Html) {
        out.open("nav", &[("class", "contents")]).open("ul", &[]);
        for (at, (level, text)) in self.listed.iter().enumerate() {
            if text.trim().is_empty() {
                continue;
            }
            let class = format!("l{}", level.number());
            let address = format!("#{}", name(at));
            out.open("li", &[("class", &class)]);
            out.open("a", &[("href", &address)]);
            out.text(text).close("a").close("li");
        }
        out.close("ul").close("nav");
    }
}

/// What a heading says, with the names that it is written with where it stands.
fn words(line: &[Inline], doc: &PageDoc<'_>) -> String {
    let named = |inline: &Inline| {
        let text = match inline {
            Inline::PageLink { page_id } => doc.names.page(*page_id).to_owned(),
            Inline::Mention { user_id, .. } => format!("@{}", doc.names.person(*user_id)),
            Inline::Text { .. } | Inline::LineBreak => return inline.clone(),
        };
        Inline::Text {
            text,
            marks: Vec::new(),
        }
    };
    plain(&line.iter().map(named).collect::<Vec<_>>())
}

fn name(at: usize) -> String {
    format!("heading-{}", at + 1)
}
