//! The walk over the document, and the elements that need only a few lines.

use super::Converter;
use super::dom::{NodeData, NodeId};
use super::kind::Kind;
use super::line::{Flow, Style, contain, into_line, text_block};
use super::notion;
use crate::document::{Block, CalloutTone, Color, HeadingLevel, TextKind};
use crate::text::shorten;
use crate::tree::NoteId;
use crate::warning::Warning;

impl Converter<'_> {
    pub(super) fn children(&mut self, id: NodeId, style: &Style, flow: &mut Flow) {
        let dom = self.dom;
        for child in dom.children(id) {
            self.node(child, style, flow);
        }
    }

    /// Converts one node. The recursion is as deep as the markup, which the parser bounds.
    pub(super) fn node(&mut self, id: NodeId, style: &Style, flow: &mut Flow) {
        let dom = self.dom;
        // Whatever comes out by now will not be used.
        if dom.work.is_exceeded() {
            return;
        }
        dom.work.charge(1);
        match dom.node(id).map(|node| &node.data) {
            Some(NodeData::Text(text)) => {
                dom.work.charge(text.len());
                flow.text(text, style);
            }
            Some(NodeData::Element { name, .. }) => {
                self.element(id, Kind::of(&name.local), style, flow);
            }
            Some(NodeData::Document | NodeData::Comment(_)) | None => {}
        }
    }

    fn element(&mut self, id: NodeId, kind: Kind, style: &Style, flow: &mut Flow) {
        self.stand_in(id, style, flow);
        match kind {
            Kind::Paragraph => self.paragraph(id, style, flow),
            Kind::Heading(level) => self.heading(id, level, style, flow),
            Kind::List(list) => self.list(id, list, style, flow),
            Kind::Quote => self.container(id, TextKind::Quote, style, flow),
            Kind::Aside => self.aside(id, style, flow),
            Kind::Details => self.toggle(id, style, flow),
            Kind::Preformatted => self.preformatted(id, style, flow),
            Kind::Rule => flow.block(Block::Divider),
            Kind::Image => self.image(id, style, flow),
            Kind::Picture => self.picture(id, style, flow),
            Kind::LineBreak => flow.line_break(),
            Kind::Input => self.input(id, style, flow),
            Kind::Table => self.table(id, style, flow),
            Kind::Figure => self.figure(id, style, flow),
            Kind::Embed => self.embed(id, style, flow),
            Kind::Formatting(mark) => {
                let mut style = style.clone();
                style.marks.add(mark);
                self.children(id, &style, flow);
            }
            Kind::Styled => self.span(id, style, flow),
            Kind::Link => self.link(id, style, flow),
            Kind::Head => self.head(id, style, flow),
            Kind::Active if self.dom.tag(id) == "style" && self.dom.is_of_drawing(id) => {}
            Kind::Active => self.active(id),
            Kind::Group => self.group(id, style, flow),
            Kind::Quotation => {
                flow.text("\u{201C}", style);
                self.children(id, style, flow);
                flow.text("\u{201D}", style);
            }
            Kind::Phrase => self.children(id, style, flow),
            Kind::UnknownBlock => {
                self.unsupported(id);
                self.group(id, style, flow);
            }
            Kind::UnknownPhrase => {
                self.unsupported(id);
                self.children(id, style, flow);
            }
        }
        // HTML does not let these have content, but inside an `<svg>` they can.
        if matches!(
            kind,
            Kind::Rule | Kind::Image | Kind::LineBreak | Kind::Input
        ) {
            self.children(id, style, flow);
        }
    }

    pub(super) fn unsupported(&mut self, id: NodeId) {
        let tag = self.dom.tag(id);
        if matches!(tag, "svg" | "canvas") {
            // One in another is a part of that.
            let parent = self.dom.node(id).and_then(|node| node.parent);
            let is_part = parent.is_some_and(|parent| self.dom.is_of_drawing(parent));
            if !is_part && !self.is_icon(id) {
                self.warn(Warning::DrawingRemoved);
            }
            return;
        }
        if self.dom.is_of_drawing(id) {
            return;
        }
        // Known to be formatting, unlike the rest.
        if Kind::is_text_style(tag) {
            self.formatting_lost(tag);
            return;
        }
        self.warn(Warning::UnsupportedElement {
            element: shorten(tag),
        });
    }

    /// Whether a drawing is one that a web page has for looks alone: it says so itself, or shows one of the signs that the
    /// page keeps elsewhere. A picture in it is no sign, whatever the page says.
    fn is_icon(&self, id: NodeId) -> bool {
        let dom = self.dom;
        let is = |name, value: &str| {
            let said = dom.attribute(id, name);
            said.is_some_and(|said| said.trim().eq_ignore_ascii_case(value))
        };
        // The two roles mean the same.
        if is("aria-hidden", "true") || is("role", "presentation") || is("role", "none") {
            return !dom.subtree(id).any(|inner| dom.tag(inner) == "image");
        }
        let mut signs = 0;
        let mut inner = dom.children(id);
        let is_sign = inner.all(|child| {
            let is_sign = dom.tag(child) == "use";
            signs += usize::from(is_sign);
            is_sign || dom.tag(child).is_empty() && dom.is_blank(child)
        });
        is_sign && signs > 0
    }

    pub(super) fn active(&mut self, id: NodeId) {
        self.warn(Warning::ActiveContentRemoved {
            element: self.dom.tag(id).to_owned(),
        });
    }

    /// The page's own title and stylesheets are not content. Anything else is misplaced content.
    fn head(&mut self, id: NodeId, style: &Style, flow: &mut Flow) {
        let dom = self.dom;
        for child in dom.children(id) {
            let is_metadata = matches!(
                dom.tag(child),
                "title" | "meta" | "link" | "style" | "script" | "base"
            );
            if !is_metadata {
                self.node(child, style, flow);
            }
        }
        flow.end_line();
    }

    /// An explicit paragraph is kept even if empty, because the author may have meant the space.
    fn paragraph(&mut self, id: NodeId, style: &Style, flow: &mut Flow) {
        flow.end_line();
        self.block_layout(id);
        let before = flow.len();
        self.children(id, style, flow);
        flow.end_line();
        if flow.len() == before {
            flow.block(text_block(TextKind::Paragraph, Vec::new(), Vec::new()));
        }
    }

    pub(super) fn group(&mut self, id: NodeId, style: &Style, flow: &mut Flow) {
        if self.dom.has_class(id, notion::DATABASE)
            && let Some(Ok(note)) = self.dom.attribute(id, "value").map(NoteId::parse)
        {
            let title = self.dom.excerpt(id, usize::MAX);
            return flow.block(Block::Database { note, title });
        }
        if self.dom.has_class(id, "page-break") {
            flow.block(Block::Divider);
        }
        if let Some(layout) = layout_class(self.dom.class(id)) {
            self.warn(Warning::LayoutLost {
                layout: shorten(layout),
            });
        }
        flow.end_line();
        if self.dom.has_class(id, notion::BELOW) {
            let below = self.blocks(id, style);
            return flow.below(below);
        }
        self.children(id, style, flow);
        flow.end_line();
    }

    /// The exporter puts the note's title above the content as a heading. That one is dropped,
    /// because a page has its title already.
    fn heading(&mut self, id: NodeId, level: HeadingLevel, style: &Style, flow: &mut Flow) {
        let is_title = self.dom.attribute(id, "data-trilium-h1").is_some();
        if is_title && self.repeats_title(id) {
            return;
        }
        self.block_layout(id);
        let blocks = self.blocks(id, style).into_iter().map(|block| {
            into_line(block).map_or_else(
                |block| *block,
                |line| text_block(TextKind::Heading(level), line, Vec::new()),
            )
        });
        flow.append(blocks.collect());
    }

    fn repeats_title(&self, id: NodeId) -> bool {
        let words = |text: &str| {
            text.split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        let title = &self.note.title;
        let prefix = self.note.prefix.as_deref().unwrap_or_default();
        // The markup is indented, so allow for some whitespace on top.
        let longest = title.len() + prefix.len() + 200;
        let heading = words(&self.dom.excerpt(id, longest));
        heading == words(title) || heading == words(&format!("{prefix} - {title}"))
    }

    fn aside(&mut self, id: NodeId, style: &Style, flow: &mut Flow) {
        if self.dom.has_class(id, notion::CALLOUT) {
            let icon = self.dom.attribute(id, notion::ICON).map(str::to_owned);
            let color = self.dom.attribute(id, notion::COLOR);
            let kind = TextKind::Notice {
                icon,
                color: color.and_then(Color::from_css),
            };
            return self.container(id, kind, style, flow);
        }
        if !self.dom.has_class(id, "admonition") {
            self.unsupported(id);
            self.group(id, style, flow);
            return;
        }
        let tone = self.dom.class(id).split_ascii_whitespace().find_map(tone);
        if tone.is_none() {
            self.warn(Warning::UnknownCallout {
                class: shorten(self.dom.class(id)),
            });
        }
        let kind = TextKind::Callout(tone.unwrap_or(CalloutTone::Note));
        self.container(id, kind, style, flow);
    }

    fn toggle(&mut self, id: NodeId, style: &Style, flow: &mut Flow) {
        let dom = self.dom;
        let summary = dom.children(id).find(|child| dom.tag(*child) == "summary");
        let title = summary.map(|summary| self.blocks(summary, style));
        let mut body = Flow::default();
        for child in dom.children(id).filter(|child| Some(*child) != summary) {
            self.node(child, style, &mut body);
        }
        let Block::Text(mut toggle) = contain(TextKind::Toggle, title.unwrap_or_default()) else {
            return;
        };
        toggle.children.extend(self.finish(body));
        flow.block(Block::Text(toggle));
    }

    fn span(&mut self, id: NodeId, style: &Style, flow: &mut Flow) {
        // The arrow back from a footnote to its reference, which has nothing to point at any more.
        let is_arrow = self.dom.has_class(id, "footnote-back-link");
        if is_arrow && self.dom.excerpt(id, 64).trim() == "^" {
            return;
        }
        // Two formulas directly beside each other would be one, and that one is broken: `\alpha` and `x` are no `\alphax`.
        if self.dom.has_class(id, "math-tex") && flow.ends_in_formula() {
            flow.text(" ", style);
        }
        let style = self.styled(id, style);
        self.children(id, &style, flow);
    }
}

fn tone(class: &str) -> Option<CalloutTone> {
    match class {
        "note" => Some(CalloutTone::Note),
        "tip" => Some(CalloutTone::Tip),
        "important" => Some(CalloutTone::Important),
        "warning" => Some(CalloutTone::Warning),
        "caution" => Some(CalloutTone::Caution),
        _ => None,
    }
}

/// The class that marks one of Trilium's own layouts, such as columns or tabs. The parts of a known
/// layout are not reported on top of it.
fn layout_class(classes: &str) -> Option<&str> {
    classes.split_ascii_whitespace().find(|class| {
        class.starts_with("trilium-")
            && !matches!(
                *class,
                "trilium-multicolumn-column"
                    | "trilium-tab"
                    | "trilium-tab-title"
                    | "trilium-tab-panel"
            )
    })
}
