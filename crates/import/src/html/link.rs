//! Links.

use std::sync::Arc;

use super::Converter;
use super::dom::NodeId;
use super::line::{Flow, Style};
use super::notion;
use crate::document::{Block, LinkTarget, NoteLinkText};
use crate::links::{Address, Anchor, data_header, is_data};
use crate::report::UnresolvedReason;
use crate::text::shorten;
use crate::tree::Note;
use crate::warning::Warning;

/// How much of a link's text is quoted in a report.
const EXCERPT_BYTES: usize = 1000;

/// Longest address that is written into the text, in bytes. Nobody can read a longer one.
const LONGEST_ADDRESS: usize = 2_000;

/// What a link's address turned out to be.
#[derive(Debug, Clone)]
pub(super) struct Target {
    pub(super) link: Option<Arc<LinkTarget>>,
    warning: Option<Warning>,
    unresolved: Option<UnresolvedReason>,
    /// The text for a link that has none.
    pub(super) label: Arc<str>,
}

/// How an attribute says where an element leads.
#[derive(Debug, Clone, Copy)]
pub(super) enum Pointer {
    Address,
    /// The id of a note alone.
    NoteId,
}

/// What a reader sees of a link in code.
#[derive(Debug, Clone, Copy)]
enum Words {
    None,
    /// Among them its address.
    Address,
    Others,
}

/// What becomes of a link in code, which has no links.
#[derive(Debug)]
pub(super) enum InCode {
    /// It is in the code, or was told of before.
    Said,
    /// It has no words, and led to a place in the same code.
    Unseen,
    /// It leads nowhere now, which is reported.
    Lost,
    /// It stands after the code.
    Follows(Target),
}

impl Target {
    /// The address outside of the export that a reader can use, also where it cannot be a link.
    fn address(&self) -> Option<&str> {
        if let Some(LinkTarget::External(url)) = self.link.as_deref() {
            return Some(url.as_str());
        }
        if let Some(Warning::AddressAsText { address }) = &self.warning {
            return Some(address);
        }
        None
    }

    /// What becomes of it in code, where its reader sees these words of it.
    fn in_code(self, words: Words) -> InCode {
        let is_kept = self.link.is_some() || self.address().is_some();
        match (words, &self.warning) {
            (Words::Address, _) => InCode::Said,
            (Words::None | Words::Others, _) if is_kept => InCode::Follows(self),
            // Highlighted code has such a mark on every line.
            (Words::None, Some(Warning::AnchorLost)) => InCode::Unseen,
            (Words::None, Some(Warning::LinkRemoved { .. })) => InCode::Lost,
            (Words::None, _) if !self.label.is_empty() => InCode::Follows(self),
            // The words of a link that leads nowhere are enough.
            (Words::None | Words::Others, _) => InCode::Lost,
        }
    }
}

impl Converter<'_> {
    pub(super) fn link(&mut self, id: NodeId, style: &Style, flow: &mut Flow) {
        // Without an address it is a place to jump to, not a link.
        let Some(address) = self.dom.uncharged_attribute(id, "href") else {
            self.children(id, style, flow);
            return;
        };
        let target = self.target(id, address);
        self.report(&target, id, address);
        if let Some(LinkTarget::File(file)) = target.link.as_deref()
            && self.dom.has_class(id, notion::FILE)
        {
            return flow.block(Block::File(Arc::clone(file)));
        }
        let before = flow.position();
        self.children(id, &style.linked(target.link.clone()), flow);
        let is_empty = flow.position() == before;
        if let Some(Warning::AddressAsText { address }) = &target.warning {
            self.say(id, address, is_empty, style, flow);
        } else if is_empty && !target.label.is_empty() {
            self.add_text(&target.label, target.link, style, flow);
        }
    }

    /// Writes an address behind the text that it belongs to, unless it is in that. The parser can repeat a link very
    /// often, and it is said once.
    fn say(&mut self, id: NodeId, address: &str, is_alone: bool, style: &Style, flow: &mut Flow) {
        let written = self.dom.uncharged_attribute(id, "href");
        let is_new = written.is_some_and(|it| self.said.insert(std::ptr::from_ref(it)));
        if !is_new {
            return;
        }
        if is_alone {
            return self.add_text(address, None, style, flow);
        }
        let longest = EXCERPT_BYTES + address.len();
        if !self.dom.excerpt(id, longest).contains(address) {
            self.add_text(&format!("({address})"), None, style, flow);
        }
    }

    /// What becomes of a link in code. Here alone is decided what is told of it: whatever is neither in the code already
    /// nor seen by nobody is reported.
    pub(super) fn link_in_code(&mut self, id: NodeId, pointer: Pointer, address: &str) -> InCode {
        // The parser can repeat an element very often, and it is told of once.
        if !self.said.insert(std::ptr::from_ref(address)) {
            return InCode::Said;
        }
        let target = match pointer {
            Pointer::NoteId => self.resolve(&format!("#root/{address}"), true),
            Pointer::Address => self.target(id, address),
        };
        let words = self.words(id, &target);
        let becomes = target.clone().in_code(words);
        match &becomes {
            InCode::Said | InCode::Unseen => {}
            InCode::Lost => self.report(&target, id, address),
            InCode::Follows(target) => {
                self.report(target, id, address);
                if target.link.is_some() {
                    self.warn(Warning::LinkInCode);
                }
            }
        }
        becomes
    }

    fn words(&self, id: NodeId, target: &Target) -> Words {
        if self.dom.is_blank(id) {
            return Words::None;
        }
        let is_said = target.address().is_some_and(|url| {
            let longest = EXCERPT_BYTES + url.len();
            self.dom.excerpt(id, longest).contains(url)
        });
        match is_said {
            true => Words::Address,
            false => Words::Others,
        }
    }

    /// Reports what is wrong with the address of an element.
    pub(super) fn report(&mut self, target: &Target, id: NodeId, address: &str) {
        if let Some(reason) = target.unresolved {
            let text = self.dom.excerpt(id, EXCERPT_BYTES);
            self.unresolved(address, text.trim(), reason);
        }
        if let Some(warning) = &target.warning {
            self.warn(warning.clone());
        }
    }

    /// The warning for an address that cannot be kept.
    pub(super) fn address_removed(address: &str) -> Warning {
        match is_data(address) {
            true => Warning::EmbeddedDataRemoved {
                header: data_header(address),
            },
            false => Warning::LinkRemoved {
                address: shorten(address),
            },
        }
    }

    /// What an address in an attribute of an element refers to. The parser can repeat the element
    /// very often, and all copies share the attribute, so this is worked out once.
    pub(super) fn target(&mut self, id: NodeId, address: &str) -> Target {
        let key = std::ptr::from_ref(address);
        if let Some(target) = self.targets.get(&key) {
            return target.clone();
        }
        let is_reference = self.dom.has_class(id, "reference-link") || self.dom.is_blank(id);
        self.dom.work.charge(address.len());
        let target = self.resolve(address, is_reference);
        self.targets.insert(key, target.clone());
        target
    }

    fn resolve(&self, address: &str, is_reference: bool) -> Target {
        let lost = |warning, unresolved, label: &str| Target {
            link: None,
            warning,
            unresolved,
            label: label.into(),
        };
        match self.links.resolve(address) {
            Address::Note { note, anchor } => Target {
                link: Some(Arc::new(LinkTarget::Note {
                    note: note.id.clone(),
                    text: match is_reference {
                        true => NoteLinkText::Title,
                        false => NoteLinkText::Custom,
                    },
                })),
                warning: (anchor == Anchor::Inside).then_some(Warning::AnchorLost),
                unresolved: None,
                label: (*note.title).into(),
            },
            // Its title is not known here, so the text stays what it is.
            Address::Elsewhere { note, anchor } => Target {
                label: note.as_str().into(),
                link: Some(Arc::new(LinkTarget::Note {
                    note,
                    text: NoteLinkText::Custom,
                })),
                warning: (anchor == Anchor::Inside).then_some(Warning::AnchorLost),
                unresolved: None,
            },
            Address::File(file) => Target {
                label: file.name.as_str().into(),
                link: Some(Arc::new(LinkTarget::File(file))),
                warning: None,
                unresolved: None,
            },
            Address::External(url) => Target {
                label: url.as_str().into(),
                link: Some(Arc::new(LinkTarget::External(url))),
                warning: None,
                unresolved: None,
            },
            Address::SkippedNote(note) => {
                lost(None, Some(UnresolvedReason::TargetSkipped), &note.title)
            }
            Address::Unknown => {
                let label = shorten(address);
                lost(None, Some(UnresolvedReason::NotInExport), &label)
            }
            Address::SamePage(anchor) => {
                let warning = (anchor == Anchor::Inside).then_some(Warning::AnchorLost);
                lost(warning, None, "")
            }
            Address::MissingAttachment => {
                let missing = Warning::MissingAttachment {
                    address: shorten(address),
                };
                let label = shorten(address);
                lost(Some(missing), Some(UnresolvedReason::FileMissing), &label)
            }
            // The content of a `data:` address says nothing to a reader.
            Address::Unsafe if is_data(address) => {
                lost(Some(Self::address_removed(address)), None, "")
            }
            Address::Unsafe if is_worth_saying(address) => {
                let address = address.trim();
                lost(
                    Some(Warning::AddressAsText {
                        address: address.to_owned(),
                    }),
                    None,
                    address,
                )
            }
            Address::Unsafe => {
                let label = shorten(address);
                lost(Some(Self::address_removed(address)), None, &label)
            }
        }
    }

    /// Writes the title of another note, linked to it.
    pub(super) fn title_link(&mut self, note: &Note, style: &Style, flow: &mut Flow) {
        let link = LinkTarget::Note {
            note: note.id.clone(),
            text: NoteLinkText::Title,
        };
        self.add_text(&note.title, Some(Arc::new(link)), style, flow);
    }
}

/// Whether this names something of the author's that a page cannot link to, such as `file:///home/ana/plan.odt` or
/// `obsidian://open?vault=garden`. A piece of a script does not.
fn is_worth_saying(address: &str) -> bool {
    let is_script = |scheme: &str| {
        let scheme: String = scheme.chars().filter(|c| c.is_ascii_alphabetic()).collect();
        scheme.to_ascii_lowercase().ends_with("script")
    };
    let scheme = address.split_once(':').map(|(scheme, _)| scheme);
    address.len() <= LONGEST_ADDRESS && scheme.is_some_and(|scheme| !is_script(scheme))
}
