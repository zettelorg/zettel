//! Places in text that stay put while others edit: Yjs relative positions.

use super::update::ROOT;
use super::wire::{Reader, WireError};

/// A Yjs relative position, as `Y.encodeRelativePosition` writes it and as y-tiptap makes one for
/// each end of a selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Anchor {
    pub(super) target: AnchorTarget,
    pub(super) side: Side,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum AnchorTarget {
    /// One character or one child.
    Item { client: u64, clock: u64 },
    /// An end of the document.
    Root,
    /// An end of an element or a text.
    Type { client: u64, clock: u64 },
}

/// Which side of the target the place is on, or which end of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Side {
    /// After the character, or at the start of the type.
    Behind,
    /// Before the character, or at the end of the type.
    Ahead,
}

impl Anchor {
    /// Decodes the bytes of `Y.encodeRelativePosition`.
    ///
    /// # Errors
    ///
    /// When the bytes are anything but exactly one relative position in a document.
    pub fn decode(bytes: &[u8]) -> Result<Self, WireError> {
        let mut reader = Reader::new(bytes);
        let target = match reader.uint()? {
            0 => AnchorTarget::Item {
                client: reader.uint()?,
                clock: reader.uint()?,
            },
            1 if reader.string()? == ROOT => AnchorTarget::Root,
            2 => AnchorTarget::Type {
                client: reader.uint()?,
                clock: reader.uint()?,
            },
            tag => {
                return Err(WireError::UnknownTag {
                    what: "kind of position in a document",
                    tag,
                });
            }
        };
        // Yjs reads a missing side as zero, which is ahead.
        let side = if !reader.is_empty() && reader.int_is_negative()? {
            Side::Behind
        } else {
            Side::Ahead
        };
        reader.finish()?;
        Ok(Self { target, side })
    }
}

/// The text between two places, over as many elements as lie between them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextRange {
    pub start: Anchor,
    pub end: Anchor,
}
