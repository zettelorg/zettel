//! Places in text that stay put while others edit: Yjs relative positions.

use super::lib0::{Reader, WireError, write_buffer, write_uint};
use super::update::ROOT;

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

    /// The bytes that [`decode`](Self::decode) reads, as `Y.encodeRelativePosition` writes them.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let numbers = |out: &mut Vec<u8>, numbers: [u64; 3]| {
            for number in numbers {
                write_uint(out, number);
            }
        };
        match self.target {
            AnchorTarget::Item { client, clock } => numbers(&mut out, [0, client, clock]),
            AnchorTarget::Root => {
                write_uint(&mut out, 1);
                write_buffer(&mut out, ROOT.as_bytes());
            }
            AnchorTarget::Type { client, clock } => numbers(&mut out, [2, client, clock]),
        }
        // 0 and -1 in lib0's `writeVarInt`.
        out.push(match self.side {
            Side::Ahead => 0x00,
            Side::Behind => 0x41,
        });
        out
    }
}

/// The text between two places, over as many elements as lie between them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextRange {
    pub start: Anchor,
    pub end: Anchor,
}

impl TextRange {
    /// All the text of the document, from its start to its end, whatever is in between by then.
    #[must_use]
    pub const fn everything() -> Self {
        Self {
            start: Anchor {
                target: AnchorTarget::Root,
                side: Side::Behind,
            },
            end: Anchor {
                target: AnchorTarget::Root,
                side: Side::Ahead,
            },
        }
    }
}

/// The most text that one mark may be put on. Whoever asks for a mark chooses its two ends, and with them
/// how much the server writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RangeLimit {
    /// UTF-16 units of text, over all the texts of the range.
    pub units: usize,
    /// Texts that have a part of the range. A line has one, and one more after each line break and mention.
    pub texts: usize,
    /// Marks of one type on the same letter, the new one among them. Each lies over the others, and whoever reads
    /// the text gets every one of them with each piece that it is cut into.
    pub overlap: usize,
}

impl RangeLimit {
    /// Whether a range of so many texts, of these lengths in UTF-16 units, is within it.
    pub(super) fn allows(self, mut lengths: impl ExactSizeIterator<Item = u64>) -> bool {
        let most = u64::try_from(self.units).unwrap_or(u64::MAX);
        lengths.len() <= self.texts
            && lengths
                .try_fold(0_u64, |sum, len| sum.checked_add(len))
                .is_some_and(|units| units <= most)
    }
}
