//! Converting a text note's HTML to blocks.
//!
//! The rule for everything not understood: keep the text, add a warning.

mod code;
mod dom;
mod edit;
mod embed;
mod foreign;
mod hoist;
mod instructions;
mod kind;
mod line;
mod link;
mod list;
mod media;
mod notion;
mod notion_head;
mod parse;
mod srcset;
mod strip;
mod style;
mod table;
mod tags;
mod walk;
mod work;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::convert::ConvertedNote;
use crate::document::{Block, Document, LinkTarget, TextKind, flatten};
use crate::links::Links;
use crate::listed::Listed;
use crate::report::{UnresolvedLink, UnresolvedReason};
use crate::text::shorten;
use crate::tree::Note;
use crate::warning::{Warning, Warnings};

use dom::{DOCUMENT, Dom, NodeData, NodeId};
use hoist::Hoisted;
use line::{Flow, Style};
pub(crate) use notion::Translate;
pub use notion::color as notion_css;
pub(crate) use notion_head::{HeadTable, NoHead, PageHead, page_head};
use parse::{BYTES_PER_NODE, NoDom};

/// Most unresolved links listed for one note.
const MAX_UNRESOLVED: usize = 1000;

/// Text that is written into a note although it is not in its markup, such as the titles of notes
/// it includes: at most this much in total, or a small note could grow without bounds.
const MAX_ADDED_BYTES: usize = 4 * 1024 * 1024;

/// What a paragraph takes beside its text while the text is taken out of the markup.
const BYTES_PER_PARAGRAPH: usize = 64;

/// What moving a block is charged as.
const UNITS_PER_BLOCK: usize = 8;

/// What writing and sorting in a warning is charged as.
const UNITS_PER_WARNING: usize = 100;

/// Converts `html`, the body of `note`. `None` if the nodes in it take more memory than `room`.
pub(crate) fn convert(
    html: &str,
    note: &Note,
    links: &Links<'_>,
    room: usize,
) -> Option<ConvertedNote> {
    let (html, room) = instructions::keep_words(html, room)?;
    let hoisted = Hoisted::new(&html);
    let converted = match parse::parse(&hoisted, room) {
        Ok(dom) => Converter::new(&dom, note, links).run(),
        Err(NoDom::TooComplex) => None,
        Err(NoDom::NoRoom) => return None,
    };
    converted.or_else(|| text_only(&hoisted, note, room))
}

/// Converts a page of Notion, as [`convert`] does a note. `translate` knows the addresses that Notion gives its pages.
pub(crate) fn convert_notion(
    html: &str,
    note: &Note,
    (links, translate): (&Links<'_>, Translate<'_>),
    room: usize,
) -> Option<ConvertedNote> {
    let (html, room) = instructions::keep_words(html, room)?;
    let hoisted = Hoisted::new(&html);
    let converted = match parse::parse(&hoisted, room) {
        Ok(mut dom) => {
            let lost = notion::translate(&mut dom, translate);
            let mut converter = Converter::new(&dom, note, links);
            lost.into_iter().for_each(|warning| converter.warn(warning));
            converter.run()
        }
        Err(NoDom::TooComplex) => None,
        Err(NoDom::NoRoom) => return None,
    };
    converted.or_else(|| text_only(&hoisted, note, room))
}

/// The fallback for markup over the parser's budget. `None` if that takes more memory than `room`.
fn text_only(html: &Hoisted<'_>, note: &Note, room: usize) -> Option<ConvertedNote> {
    // Each tag may end a paragraph.
    let most = html.html.matches('<').count();
    if most > room / BYTES_PER_PARAGRAPH {
        return None;
    }
    let mut flow = Flow::default();
    let strip::Stripped {
        paragraphs,
        embedded,
    } = strip::strip(&html.html);
    if paragraphs.len() > room / BYTES_PER_NODE {
        return None;
    }
    // As in the regular conversion, the exported title is not content.
    let skipped = usize::from(
        paragraphs
            .first()
            .is_some_and(|first| **first == *note.title),
    );
    for paragraph in paragraphs.into_iter().skip(skipped) {
        let text = html.restore(&paragraph).unwrap_or(paragraph);
        flow.text(&text, &Style::default());
        flow.end_line();
    }
    let comments = html
        .html
        .matches("<!--")
        .count()
        .min(html.html.matches("-->").count());
    let mut warnings = Warnings::default();
    warnings.add(Warning::MarkupTooComplex);
    for _ in 0..comments {
        let text = "…".to_owned();
        warnings.add(Warning::CommentRemoved { text });
    }
    for header in embedded {
        warnings.add(Warning::EmbeddedDataRemoved { header });
    }
    let (warnings, losses) = warnings.into_lists();
    Some(ConvertedNote {
        document: Document {
            blocks: flow.finish(),
        },
        warnings,
        losses,
        ..ConvertedNote::default()
    })
}

/// The state of one conversion. Its methods are spread over the sibling modules by element.
struct Converter<'a> {
    dom: &'a Dom,
    links: &'a Links<'a>,
    note: &'a Note,
    warnings: Warnings,
    unresolved: Listed<UnresolvedLink>,
    /// The targets of link addresses, by where the address is in memory. The parser can repeat a
    /// link in every later paragraph, and those copies share their attributes.
    targets: HashMap<*const str, link::Target>,
    /// Addresses that stand in the text already, by where they are in memory.
    said: HashSet<*const str>,
    /// Checkboxes that became the state of their list item.
    used_checkboxes: HashSet<NodeId>,
    added_bytes: usize,
}

impl<'a> Converter<'a> {
    fn new(dom: &'a Dom, note: &'a Note, links: &'a Links<'a>) -> Self {
        Self {
            dom,
            links,
            note,
            warnings: Warnings::default(),
            unresolved: Listed::default(),
            targets: HashMap::new(),
            said: HashSet::new(),
            used_checkboxes: HashSet::new(),
            added_bytes: 0,
        }
    }

    /// Converts the whole document; `None` if that would be too much work.
    fn run(mut self) -> Option<ConvertedNote> {
        let mut flow = Flow::default();
        self.children(DOCUMENT, &Style::default(), &mut flow);
        self.comments();
        if self.dom.work.is_exceeded() {
            return None;
        }
        let (blocks, moved) = flatten(flow.finish());
        for _ in 0..moved {
            self.warn(Warning::NestingFlattened);
        }
        let (warnings, losses) = self.warnings.into_lists();
        Some(ConvertedNote {
            document: Document { blocks },
            warnings,
            losses,
            unresolved_links: self.unresolved,
        })
    }

    /// Comments are never shown, but somebody may have hidden a remark in one.
    fn comments(&mut self) {
        let dom = self.dom;
        for id in dom.subtree(DOCUMENT) {
            if let Some(NodeData::Comment(text)) = dom.node(id).map(|node| &node.data)
                && !text.is_empty()
            {
                self.warn(Warning::CommentRemoved { text: text.clone() });
            }
        }
    }

    /// Converts a container's children on their own and wraps them in one text block.
    fn container(&mut self, id: NodeId, kind: TextKind, style: &Style, flow: &mut Flow) {
        let blocks = self.blocks(id, style);
        flow.block(line::contain(kind, blocks));
    }

    /// Converts a container's children on their own.
    fn blocks(&mut self, id: NodeId, style: &Style) -> Vec<Block> {
        let mut flow = Flow::default();
        self.children(id, style, &mut flow);
        self.finish(flow)
    }

    /// Every warning goes through here, because each costs far more than the markup that causes it.
    fn warn(&mut self, warning: Warning) {
        self.dom.work.charge(UNITS_PER_WARNING);
        self.warnings.add(warning);
    }

    /// The blocks of a finished part. The caller will move each of them.
    fn finish(&self, flow: Flow) -> Vec<Block> {
        let blocks = flow.finish();
        self.dom
            .work
            .charge(blocks.len().saturating_mul(UNITS_PER_BLOCK));
        blocks
    }

    /// Writes text that is not in the markup, linked to what it stands for.
    fn add_text(
        &mut self,
        text: &str,
        link: Option<Arc<LinkTarget>>,
        style: &Style,
        flow: &mut Flow,
    ) {
        let text = match self.added_bytes < MAX_ADDED_BYTES {
            true => text,
            false => "…",
        };
        self.added_bytes += text.len();
        flow.word(text, &style.linked(link));
    }

    fn unresolved(&mut self, address: &str, text: &str, reason: UnresolvedReason) {
        let link = UnresolvedLink {
            address: shorten(address),
            text: shorten(text),
            reason,
        };
        self.dom.work.charge(UNITS_PER_WARNING);
        self.unresolved.push(link, MAX_UNRESOLVED);
    }
}
