//! Marks: formatting over a range of text, stored the way y-tiptap stores it.

use std::collections::BTreeMap;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use sha2::{Digest, Sha256};

use super::lib0::{write_buffer, write_uint};
use super::value::{AttrValue, Attributes, OpaqueValue};

/// y-tiptap folds the hash in an overlapping mark's name to this many bytes.
const HASH_BYTES: usize = 6;

/// The name a mark is stored under.
///
/// Yjs keeps one value per name on each character. So a mark that may cover the same text twice,
/// such as a comment, needs a name of its own for every one: y-tiptap appends a hash of the mark.
/// An editor that finds any other name rewrites the mark, so the hash has to match to the byte.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MarkName(String);

/// By its text, which is all that it is and what it is ordered by.
impl std::borrow::Borrow<str> for MarkName {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl MarkName {
    /// The name of a mark that cannot overlap itself: its type.
    #[must_use]
    pub fn plain(mark_type: &str) -> Self {
        Self(mark_type.to_owned())
    }

    /// The name of a mark that can overlap itself, as in `comment--mFlT1Q5S`.
    ///
    /// `attributes` are all attributes the editor's schema gives this mark, **in the order of the
    /// schema**, with `None` for one that is `null`: the order is part of the hash.
    #[must_use]
    pub fn overlapping(mark_type: &str, attributes: &[(&str, Option<&str>)]) -> Self {
        let hash = BASE64.encode(fold(&Sha256::digest(mark_json(mark_type, attributes))));
        Self(format!("{mark_type}--{hash}"))
    }

    pub(super) fn stored(name: String) -> Self {
        Self(name)
    }

    /// The whole name, hash included.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The type of the mark: the name up to the hash.
    #[must_use]
    pub fn mark_type(&self) -> &str {
        Self::type_of(&self.0)
    }

    /// The same of a name as it is in a document.
    pub(super) fn type_of(name: &str) -> &str {
        name.split_once("--").map_or(name, |(kind, _)| kind)
    }
}

/// `mark.toJSON()` of ProseMirror in lib0's `encodeAny`, which is what y-tiptap hashes.
fn mark_json(mark_type: &str, attributes: &[(&str, Option<&str>)]) -> Vec<u8> {
    const NULL: u8 = 126;
    const STRING: u8 = 119;
    const OBJECT: u8 = 118;

    let mut out = vec![OBJECT, if attributes.is_empty() { 1 } else { 2 }];
    write_buffer(&mut out, b"type");
    out.push(STRING);
    write_buffer(&mut out, mark_type.as_bytes());
    if attributes.is_empty() {
        return out;
    }
    write_buffer(&mut out, b"attrs");
    out.push(OBJECT);
    write_uint(&mut out, attributes.len() as u64);
    for (name, value) in attributes {
        write_buffer(&mut out, name.as_bytes());
        match value {
            Some(text) => {
                out.push(STRING);
                write_buffer(&mut out, text.as_bytes());
            }
            None => out.push(NULL),
        }
    }
    out
}

fn fold(digest: &[u8]) -> [u8; HASH_BYTES] {
    let mut folded = [0; HASH_BYTES];
    for chunk in digest.chunks(HASH_BYTES) {
        for (out, byte) in folded.iter_mut().zip(chunk) {
            *out ^= byte;
        }
    }
    folded
}

/// What a mark holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkValue {
    /// What every editor writes, `{}` for a mark without attributes.
    Attributes(Attributes),
    /// Anything else a peer wrote.
    Opaque(OpaqueValue),
}

impl MarkValue {
    pub(super) fn fits_a_mark(&self) -> bool {
        match self {
            Self::Attributes(attributes) => attributes.values().all(AttrValue::fits_a_mark),
            Self::Opaque(value) => value.fits_a_mark(),
        }
    }

    pub(super) fn weight(&self) -> usize {
        match self {
            Self::Attributes(attributes) => attributes_weight(attributes),
            Self::Opaque(value) => AttrValue::Opaque(value.clone()).weight(),
        }
    }
}

pub(super) fn attributes_weight(attributes: &Attributes) -> usize {
    let weight = |(name, value): (&String, &AttrValue)| name.len() + value.weight() + 8;
    attributes.iter().map(weight).sum()
}

/// The marks on a run of text, by name. Their order means nothing: browsers disagree on it.
pub type Marks = BTreeMap<MarkName, MarkValue>;

/// One mark to put on text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    pub name: MarkName,
    pub attributes: Attributes,
}

impl Mark {
    /// A mark that cannot overlap itself and has no attributes, such as bold.
    #[must_use]
    pub fn plain(mark_type: &str) -> Self {
        Self {
            name: MarkName::plain(mark_type),
            attributes: Attributes::new(),
        }
    }

    /// A mark that can overlap itself. See [`MarkName::overlapping`] for `attributes`.
    #[must_use]
    pub fn overlapping(mark_type: &str, attributes: &[(&str, Option<&str>)]) -> Self {
        let value = |value: Option<&str>| value.map_or(AttrValue::Null, AttrValue::from);
        Self {
            name: MarkName::overlapping(mark_type, attributes),
            attributes: attributes
                .iter()
                .map(|(name, text)| ((*name).to_owned(), value(*text)))
                .collect(),
        }
    }
}

#[cfg(test)]
#[path = "mark_tests.rs"]
mod tests;
