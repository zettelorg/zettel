//! Code blocks, which hold plain text only.

use super::Converter;
use super::dom::{NodeData, NodeId};
use super::kind::Kind;
use super::line::{Flow, Style};
use crate::document::{Block, CodeBlock};
use crate::language::CodeLanguage;

/// The text of a code block under construction.
#[derive(Debug, Default)]
struct Code {
    text: String,
    language: Option<CodeLanguage>,
    /// A block element ended, so whatever follows is on a new line.
    needs_break: bool,
    images: Vec<NodeId>,
}

impl Code {
    fn end_line(&mut self) {
        self.needs_break = !self.text.is_empty() && !self.text.ends_with('\n');
    }

    fn push(&mut self, text: &str) {
        if self.needs_break && !text.is_empty() {
            self.text.push('\n');
            self.needs_break = false;
        }
        self.text.push_str(text);
    }
}

impl Converter<'_> {
    pub(super) fn preformatted(&mut self, id: NodeId, style: &Style, flow: &mut Flow) {
        let mut code = Code::default();
        self.code(id, &mut code);
        flow.block(Block::Code(CodeBlock {
            language: code.language,
            text: code.text,
        }));
        // They have no place in the code, so they follow it.
        for image in code.images {
            self.image(image, style, flow);
            flow.end_line();
        }
    }

    fn code(&mut self, id: NodeId, code: &mut Code) {
        let dom = self.dom;
        if code.language.is_none() {
            code.language = CodeLanguage::from_class(dom.class(id));
        }
        for child in dom.children(id) {
            match dom.node(child).map(|node| &node.data) {
                Some(NodeData::Text(text)) => code.push(text),
                Some(NodeData::Element { .. }) => self.code_element(child, code),
                Some(NodeData::Comment(_) | NodeData::Document) | None => {}
            }
        }
    }

    fn code_element(&mut self, id: NodeId, code: &mut Code) {
        let dom = self.dom;
        let tag = dom.tag(id);
        let kind = Kind::of(tag);
        match kind {
            Kind::LineBreak => code.push("\n"),
            Kind::Active => {
                self.active(id);
                return;
            }
            Kind::Image => {
                self.formatting_lost("image in code");
                code.images.push(id);
            }
            Kind::Input => {
                if let Some(value) = self.input_value(id) {
                    code.push(value);
                }
            }
            Kind::Embed | Kind::Table => self.unsupported(id),
            Kind::Paragraph
            | Kind::Heading(_)
            | Kind::List(_)
            | Kind::Quote
            | Kind::Aside
            | Kind::Details
            | Kind::Preformatted
            | Kind::Rule
            | Kind::Figure
            | Kind::Formatting(_)
            | Kind::Styled
            | Kind::Head
            | Kind::Link
            | Kind::Group
            | Kind::Phrase
            | Kind::Quotation
            | Kind::UnknownBlock
            | Kind::UnknownPhrase => {}
        }
        // An image is not lost, so its address is not either.
        let addresses = ["href", "data-url", "data-note-id", "src", "data"];
        let is_image = kind == Kind::Image;
        for name in addresses.into_iter().filter(|_| !is_image) {
            if let Some(address) = dom.attribute(id, name) {
                self.warn(Self::address_removed(address));
            }
        }
        if Kind::is_block(tag) {
            code.end_line();
            self.code(id, code);
            code.end_line();
        } else {
            self.code(id, code);
        }
    }
}
