//! Finds the text between two anchors.

use y_octo::{
    AbsolutePosition, Any, Doc, Id, RelativePosition, TextDeltaOp, TextInsert, TypeIdentity, Value,
    XMLFragment, XMLText,
};

use super::read::TOO_DEEP;
use super::write::{Parent, TextPart};
use crate::engine::anchor::{Anchor, AnchorTarget, RangeLimit, Side, TextRange};
use crate::engine::config::MarkHolders;
use crate::engine::edit::Beside;
use crate::engine::error::EditRefusal;
use crate::engine::mark::MarkName;
use crate::engine::update::{ROOT, utf16_len};

/// Which texts of a range somebody wants.
pub(super) enum Texts<'a> {
    /// The ones to put a mark on: only the texts of elements that take marks. One with anything but characters
    /// in it is refused.
    ToMark(&'a MarkHolders),
    /// The ones to take the mark with this name off: only the texts that carry it, whatever else is in them.
    Carrying(&'a str),
}

impl Texts<'_> {
    /// Whether the texts right in `parent` can be among them.
    fn can_be_in(&self, parent: &Parent) -> bool {
        match (self, parent) {
            (Self::Carrying(_), _) => true,
            (Self::ToMark(_), Parent::Root(_)) => false,
            (Self::ToMark(holders), Parent::Element(element)) => {
                holders.contains(&element.tag_name())
            }
        }
    }

    fn has(&self, text: &XMLText) -> bool {
        match self {
            Self::ToMark(_) => true,
            Self::Carrying(name) => carries(text, name),
        }
    }
}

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

/// The characters between the two ends of `range`, text by text, of the texts that are `wanted`.
pub(super) fn texts_in(
    doc: &Doc,
    root: &XMLFragment,
    range: &TextRange,
    wanted: &Texts<'_>,
) -> Result<Vec<TextPart>, EditRefusal> {
    let ends = [
        resolve(doc, &range.start).ok_or(EditRefusal::RangeGone)?,
        resolve(doc, &range.end).ok_or(EditRefusal::RangeGone)?,
    ];
    let mut walk = Walk {
        ends: ends.each_ref().map(|end| &end.r#type),
        found: [None, None],
        wanted,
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
        parts.extend(text.part_between(&start, &end, wanted)?);
    }
    if parts.is_empty() {
        return Err(EditRefusal::EmptyRange);
    }
    Ok(parts)
}

/// The characters that a mark between the two ends of `range` would lie on, text by text, if so much text may
/// have one mark.
pub(super) fn text_to_mark(
    doc: &Doc,
    root: &XMLFragment,
    range: &TextRange,
    most: RangeLimit,
    holders: &MarkHolders,
) -> Result<Vec<String>, EditRefusal> {
    let parts = texts_in(doc, root, range, &Texts::ToMark(holders))?;
    if !most.allows(parts.iter().map(|part| part.len)) {
        return Err(EditRefusal::RangeTooLong { most });
    }
    let characters = |part: &TextPart| {
        let ends = part.start..part.start + part.len;
        let mut at = 0;
        let mut inside = String::new();
        for character in content(&part.text)?.chars() {
            if ends.contains(&at) {
                inside.push(character);
            }
            at += character.len_utf16() as u64;
        }
        Ok(inside)
    };
    parts.iter().map(characters).collect()
}

/// Where an anchor is by now: in which element or text, and behind how many of the things that show in
/// it. `None` for what the document does not have, or has in something that is gone.
pub(super) fn resolve(doc: &Doc, anchor: &Anchor) -> Option<AbsolutePosition> {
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

/// Collects the wanted texts in the order of the document, and the ways to two types on the side: y-octo
/// cannot say where in the tree a type is.
struct Walk<'a> {
    ends: [&'a TypeIdentity; 2],
    found: [Option<Vec<usize>>; 2],
    wanted: &'a Texts<'a>,
    texts: Vec<Text>,
}

impl Walk<'_> {
    fn notice(&mut self, identity: &TypeIdentity, path: &[usize]) {
        for (end, found) in self.ends.iter().zip(&mut self.found) {
            if *end == identity {
                *found = Some(path.to_vec());
            }
        }
    }

    fn descend(&mut self, parent: &Parent, path: &mut Vec<usize>) {
        if path.len() > TOO_DEEP {
            return;
        }
        let can_have = self.wanted.can_be_in(parent);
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
                    if can_have && self.wanted.has(&text) {
                        let path = path.clone();
                        self.texts.push(Text { path, text });
                    }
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
    fn part_between(
        self,
        start: &Place,
        end: &Place,
        wanted: &Texts<'_>,
    ) -> Result<Option<TextPart>, EditRefusal> {
        let len = self.text.len();
        let from = self.offset_of(start, len);
        let to = self.offset_of(end, len);
        if from >= to {
            return Ok(None);
        }
        let content = match wanted {
            Texts::ToMark(_) => content(&self.text)?,
            // All of a text is whole characters, whatever they are.
            Texts::Carrying(_) if (from, to) == (0, len) => String::new(),
            Texts::Carrying(_) => characters(&self.text, Some(OTHER))?,
        };
        let (start, end) = match content.is_empty() {
            true => (from, to),
            false => (character_start(&content, from), character_end(&content, to)),
        };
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

/// What stands for a thing in a text that is no character, where only its place counts: one UTF-16 unit, as
/// Yjs counts it.
const OTHER: char = '\u{fffc}';

/// The characters of a text.
pub(super) fn content(text: &XMLText) -> Result<String, EditRefusal> {
    characters(text, None)
}

/// The characters of a text, with `other` for each thing in it that is none. Without `other`, a text with
/// such a thing is refused.
fn characters(text: &XMLText, other: Option<char>) -> Result<String, EditRefusal> {
    let mut content = String::new();
    for op in text.to_delta() {
        match (op, other) {
            (
                TextDeltaOp::Insert {
                    insert: TextInsert::Text(text),
                    ..
                },
                _,
            ) => content.push_str(&text),
            (
                TextDeltaOp::Insert {
                    insert: TextInsert::Embed(things),
                    ..
                },
                Some(other),
            ) => content.extend(std::iter::repeat_n(other, things.len())),
            (
                TextDeltaOp::Insert { .. }
                | TextDeltaOp::Retain { .. }
                | TextDeltaOp::Delete { .. },
                _,
            ) => return Err(EditRefusal::ForeignContent),
        }
    }
    if utf16_len(&content) == text.len() {
        Ok(content)
    } else {
        Err(EditRefusal::ForeignContent)
    }
}

/// The most marks of the type of `name` that one place in `parts` has, of those that count `beside` it,
/// without the mark `name` itself.
pub(super) fn most_marks_like(parts: &[TextPart], name: &MarkName, beside: &Beside) -> usize {
    let like = |(key, value): (&String, &Any)| {
        *value != Any::Null
            && key != name.as_str()
            && MarkName::type_of(key) == name.mark_type()
            && beside.counts(key)
    };
    let most_in = |part: &TextPart| {
        let mut at = 0;
        let mut most = 0;
        for op in part.text.to_delta() {
            let TextDeltaOp::Insert { insert, format } = op else {
                continue;
            };
            let from = at;
            at += match insert {
                TextInsert::Text(text) => utf16_len(&text),
                TextInsert::Embed(things) => things.len() as u64,
            };
            if from < part.start + part.len && at > part.start {
                most = most.max(format.iter().flatten().filter(|mark| like(*mark)).count());
            }
        }
        most
    };
    parts.iter().map(most_in).max().unwrap_or(0)
}

/// Whether some of the text has the mark with this name.
fn carries(text: &XMLText, name: &str) -> bool {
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
