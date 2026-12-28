//! Finds the text between two anchors.

use y_octo::{
    AbsolutePosition, Any, Doc, Id, RelativePosition, TextDeltaOp, TextInsert, TypeIdentity, Value,
    XMLFragment, XMLText,
};

use super::read::TOO_DEEP;
use super::write::{Parent, TextPart};
use crate::engine::anchor::{Anchor, AnchorTarget, Side, TextRange};
use crate::engine::error::EditRefusal;
use crate::engine::update::{ROOT, utf16_len};

/// A place in the document: the way to an element or a text, then an offset in it.
struct Place {
    path: Vec<usize>,
    offset: u64,
}

/// A text, and the way to it.
struct Text {
    path: Vec<usize>,
    text: XMLText,
}

/// The characters between the two ends of `range`, text by text.
pub(super) fn texts_in(
    doc: &Doc,
    root: &XMLFragment,
    range: &TextRange,
) -> Result<Vec<TextPart>, EditRefusal> {
    let ends = [
        resolve(doc, &range.start).ok_or(EditRefusal::RangeGone)?,
        resolve(doc, &range.end).ok_or(EditRefusal::RangeGone)?,
    ];
    let mut walk = Walk {
        wanted: ends.each_ref().map(|end| &end.r#type),
        found: [None, None],
        texts: Vec::new(),
    };
    let root_identity = TypeIdentity::Root(ROOT.to_owned());
    walk.notice(&root_identity, &[]);
    walk.descend(&Parent::Root(root.clone()), &mut Vec::new());

    let [Some(start), Some(end)] = walk.found else {
        return Err(EditRefusal::RangeGone);
    };
    let [start_offset, end_offset] = ends.each_ref().map(|end| end.index);
    let start = Place {
        path: start,
        offset: start_offset,
    };
    let end = Place {
        path: end,
        offset: end_offset,
    };

    let mut parts = Vec::new();
    for text in walk.texts {
        parts.extend(text.part_between(&start, &end)?);
    }
    if parts.is_empty() {
        return Err(EditRefusal::EmptyRange);
    }
    Ok(parts)
}

fn resolve(doc: &Doc, anchor: &Anchor) -> Option<AbsolutePosition> {
    let mut position = RelativePosition {
        r#type: None,
        tname: None,
        item: None,
        assoc: match anchor.side {
            Side::Behind => -1,
            Side::Ahead => 0,
        },
    };
    match anchor.target {
        AnchorTarget::Item { client, clock } => position.item = Some(Id::new(client, clock)),
        AnchorTarget::Type { client, clock } => position.r#type = Some(Id::new(client, clock)),
        AnchorTarget::Root => position.tname = Some(ROOT.to_owned()),
    }
    // Nothing is undone in this document, so there are no such deletions to follow.
    doc.resolve_relative_position(&position, false)
}

/// Collects every text in the order of the document, and the ways to two types on the side: y-octo
/// cannot say where in the tree a type is.
struct Walk<'a> {
    wanted: [&'a TypeIdentity; 2],
    found: [Option<Vec<usize>>; 2],
    texts: Vec<Text>,
}

impl Walk<'_> {
    fn notice(&mut self, identity: &TypeIdentity, path: &[usize]) {
        for (wanted, found) in self.wanted.iter().zip(&mut self.found) {
            if *wanted == identity {
                *found = Some(path.to_vec());
            }
        }
    }

    fn descend(&mut self, parent: &Parent, path: &mut Vec<usize>) {
        if path.len() > TOO_DEEP {
            return;
        }
        for (index, child) in parent.children().into_iter().enumerate() {
            path.push(index);
            match child {
                Value::XMLElement(element) => {
                    if let Ok(identity) = element.identity() {
                        self.notice(&identity, path);
                    }
                    self.descend(&Parent::Element(element), path);
                }
                Value::XMLText(text) => {
                    if let Ok(identity) = text.identity() {
                        self.notice(&identity, path);
                    }
                    let path = path.clone();
                    self.texts.push(Text { path, text });
                }
                Value::Any(_)
                | Value::Doc(_)
                | Value::Array(_)
                | Value::Map(_)
                | Value::Text(_)
                | Value::XMLFragment(_)
                | Value::XMLHook(_) => {}
            }
            path.pop();
        }
    }
}

impl Text {
    fn part_between(self, start: &Place, end: &Place) -> Result<Option<TextPart>, EditRefusal> {
        let len = self.text.len();
        let from = self.offset_of(start, len);
        let to = self.offset_of(end, len);
        if from >= to {
            return Ok(None);
        }
        let content = content(&self.text)?;
        let start = character_start(&content, from);
        let end = character_end(&content, to);
        Ok(Some(TextPart {
            text: self.text,
            start,
            len: end - start,
        }))
    }

    /// Where `place` is as seen from this text: at an offset in it, or at one of its ends.
    fn offset_of(&self, place: &Place, len: u64) -> u64 {
        if self.path == place.path {
            return place.offset.min(len);
        }
        // The place is before the child at its offset, so that child and all after it come later.
        let next_child = usize::try_from(place.offset).unwrap_or(usize::MAX);
        let place = place.path.iter().copied().chain([next_child]);
        if self.path.iter().copied().ge(place) {
            0
        } else {
            len
        }
    }
}

/// The characters of a text.
pub(super) fn content(text: &XMLText) -> Result<String, EditRefusal> {
    let mut content = String::new();
    for op in text.to_delta() {
        match op {
            TextDeltaOp::Insert {
                insert: TextInsert::Text(text),
                ..
            } => content.push_str(&text),
            TextDeltaOp::Insert { .. }
            | TextDeltaOp::Retain { .. }
            | TextDeltaOp::Delete { .. } => return Err(EditRefusal::ForeignContent),
        }
    }
    if utf16_len(&content) == text.len() {
        Ok(content)
    } else {
        Err(EditRefusal::ForeignContent)
    }
}

/// Whether some of the text has the mark with this name.
pub(super) fn carries(text: &XMLText, name: &str) -> bool {
    text.to_delta().iter().any(|op| match op {
        TextDeltaOp::Insert { format, .. } | TextDeltaOp::Retain { format, .. } => format
            .as_ref()
            .and_then(|marks| marks.get(name))
            .is_some_and(|value| *value != Any::Null),
        TextDeltaOp::Delete { .. } => false,
    })
}

/// The start of the character that `offset` is in. Yjs replaces both halves of a character that is
/// cut in two, so no mark may begin or end inside one.
fn character_start(text: &str, offset: u64) -> u64 {
    boundaries(text)
        .take_while(|at| *at <= offset)
        .last()
        .unwrap_or(0)
}

/// The end of the character that `offset` is in.
fn character_end(text: &str, offset: u64) -> u64 {
    boundaries(text).find(|at| *at >= offset).unwrap_or(offset)
}

/// The offsets between characters, both ends included.
pub(super) fn boundaries(text: &str) -> impl Iterator<Item = u64> {
    let ends = text.chars().scan(0, |at, character| {
        *at += character.len_utf16() as u64;
        Some(*at)
    });
    std::iter::once(0).chain(ends)
}
