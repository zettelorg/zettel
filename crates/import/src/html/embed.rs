//! Other things shown inside a note: included notes, link previews, video, audio and web pages.
//! Each becomes a link.

use std::sync::Arc;

use super::Converter;
use super::dom::NodeId;
use super::line::{Flow, Style};
use crate::document::{Block, LinkTarget};
use crate::links::Address;
use crate::report::UnresolvedReason;
use crate::text::shorten;
use crate::tree::NoteId;
use crate::warning::Warning;

impl Converter<'_> {
    /// Handles an element that stands for something else. Trilium marks these by attributes and
    /// has changed the element over time: an included note was a `section` and is now a `figure`,
    /// a link preview can be a `section` or a `span`.
    pub(super) fn stand_in(&mut self, id: NodeId, style: &Style, flow: &mut Flow) {
        let dom = self.dom;
        if let Some(note) = dom.uncharged_attribute(id, "data-note-id") {
            self.included_note(note, style, flow);
        }
        let address = dom
            .uncharged_attribute(id, "data-url")
            .or_else(|| dom.uncharged_attribute(id, "data-href"));
        if let Some(address) = address.filter(|address| !address.is_empty())
            && dom.is_blank(id)
        {
            let title = dom.uncharged_attribute(id, "data-title");
            self.embedded(id, address, title, style, flow);
            if let Some(description) = dom.uncharged_attribute(id, "data-description") {
                self.add_text(description, None, style, flow);
            }
        }
    }

    fn included_note(&mut self, id: &str, style: &Style, flow: &mut Flow) {
        flow.end_line();
        let target = NoteId::parse(id).map_or(Address::Unknown, |id| self.links.note(&id));
        match target {
            Address::Note { note, .. } => {
                self.warn(Warning::IncludedNoteAsLink {
                    note: note.id.clone(),
                });
                self.title_link(note, style, flow);
            }
            Address::SkippedNote(note) => {
                self.unresolved(id, &note.title, UnresolvedReason::TargetSkipped);
                self.add_text(&note.title, None, style, flow);
            }
            Address::File(_)
            | Address::External(_)
            | Address::SamePage(_)
            | Address::MissingAttachment
            | Address::Elsewhere { .. }
            | Address::Unknown
            | Address::Unsafe => {
                self.unresolved(id, "", UnresolvedReason::NotInExport);
                self.add_text(&shorten(id), None, style, flow);
            }
        }
    }

    /// Video, audio and embedded pages.
    pub(super) fn embed(&mut self, id: NodeId, style: &Style, flow: &mut Flow) {
        let dom = self.dom;
        let address = dom.children(id).chain([id]).find_map(|node| {
            ["src", "url", "data"]
                .iter()
                .find_map(|name| dom.uncharged_attribute(node, name))
        });
        match address {
            Some(address) => self.embedded(id, address, None, style, flow),
            None => self.unsupported(id),
        }
        self.children(id, style, flow);
    }

    fn embedded(
        &mut self,
        id: NodeId,
        address: &str,
        title: Option<&str>,
        style: &Style,
        flow: &mut Flow,
    ) {
        let target = self.target(id, address);
        self.report(&target, id, address);
        // A video or a sound of the export plays where it stands, and any other file is there as one.
        if let Some(LinkTarget::File(file)) = target.link.as_deref() {
            return flow.block(Block::File(Arc::clone(file)));
        }
        self.warn(Warning::EmbedAsLink {
            address: shorten(address),
        });
        let title = title.map(shorten).filter(|title| !title.is_empty());
        let label = title.as_deref().unwrap_or(&target.label);
        self.add_text(label, target.link, style, flow);
    }
}
