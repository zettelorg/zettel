//! A look through an update before the engine decodes it.
//!
//! It walks the bytes of a Yjs V1 update once and notes what each struct refers to and how much
//! there is. It refuses what no editor of ours writes, so the tree can show whatever a document
//! holds.

use std::ops::Range;

use serde_json::Value as Json;

use super::clocks::Clocks;
use super::error::Refusal;
use super::lib0::{MAX_SAFE_INTEGER, Reader, WireError};
use super::ranges::{Ranges, union};
use zettel_api::BlockId;

/// The one root type of a document, the name Tiptap uses unless told otherwise.
pub(super) const ROOT: &str = "default";

/// Nesting inside one attribute value.
const MAX_VALUE_DEPTH: usize = 32;

/// One clock of one client: the name of a character, an element or anything else that was added.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct Id {
    pub(super) client: u64,
    pub(super) clock: u64,
}

/// The name of the attribute by which a block, or a mention, is known in its page.
pub(super) const ID: &str = "id";

/// Which attribute a value is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Attribute {
    /// The one named [`ID`]. Browsers keep what they know of a block under it.
    Name,
    Other,
}

impl Attribute {
    fn of(key: &str) -> Self {
        if key == ID { Self::Name } else { Self::Other }
    }
}

/// What a value can be used for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Worth<'a> {
    /// A text that could be an id.
    Name(&'a str),
    /// No text at all. A block with such an id is one without.
    Anything,
    /// A text that is no id.
    NoName,
}

/// Where a struct belongs, as far as its bytes say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// Next to at least one other, in the same parent as that one.
    Beside { left: Option<Id>, right: Option<Id> },
    /// The first one in the document.
    Root,
    /// The first one in this parent.
    In(Id),
    /// The first value of an attribute of this parent.
    Attribute(Id, Attribute),
    /// Nowhere: something collected as garbage, or a gap.
    Nowhere,
}

/// What a struct holds, as far as anybody here wants to know.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Holds<'a> {
    /// Clocks that are left out.
    Gap,
    Element,
    /// A text without anything in it yet.
    TextNode,
    /// Characters of a text.
    Text(&'a str),
    /// Where a mark begins or ends in a text.
    Mark,
    /// The value of an attribute.
    Value(Worth<'a>),
    /// Something that was deleted.
    Nothing,
}

/// One struct.
#[derive(Debug)]
pub(super) struct Step<'a> {
    pub(super) len: u64,
    pub(super) place: Place,
    pub(super) holds: Holds<'a>,
}

/// The structs of one client, one after the other.
#[derive(Debug)]
pub(super) struct Section<'a> {
    pub(super) client: u64,
    pub(super) start: u64,
    pub(super) steps: Vec<Step<'a>>,
}

impl<'a> Section<'a> {
    /// The steps with the clock each begins at.
    pub(super) fn steps(&self) -> impl Iterator<Item = (Id, &Step<'a>)> {
        let client = self.client;
        self.steps.iter().scan(self.start, move |next, step| {
            let clock = *next;
            *next += step.len;
            Some((Id { client, clock }, step))
        })
    }
}

/// Deleted clocks of one client: from `start` up to `end`, which is not included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Deletion {
    pub(super) client: u64,
    pub(super) start: u64,
    pub(super) end: u64,
}

/// What an update holds.
#[derive(Debug, Default)]
pub(super) struct UpdateScan<'a> {
    pub(super) sections: Vec<Section<'a>>,
    pub(super) deleted: Vec<Deletion>,
    pub(super) structs: usize,
}

impl UpdateScan<'_> {
    pub(super) fn is_empty(&self) -> bool {
        self.structs == 0 && self.deleted.is_empty()
    }

    /// The structs and the deleted ranges.
    pub(super) fn changes(&self) -> usize {
        self.structs + self.deleted.len()
    }

    /// How many of its `bytes` at most are for structs that a document with these clocks does not have.
    /// Zero when it has all of them.
    pub(super) fn bytes_new_to(&self, clocks: &Clocks, bytes: usize) -> usize {
        let is_new = |(id, step): &(Id, &Step<'_>)| id.clock + step.len > clocks.of(id.client);
        let steps = || self.sections.iter().flat_map(Section::steps);
        if !steps().any(|step| is_new(&step)) {
            return 0;
        }
        // Text is all that can be large. A unit of UTF-16 has at least one byte.
        let known = steps().filter(|(_, step)| matches!(step.holds, Holds::Text(_)));
        let known = known.map(|(id, step)| {
            let units = clocks.of(id.client).saturating_sub(id.clock).min(step.len);
            usize::try_from(units).unwrap_or(0)
        });
        bytes.saturating_sub(known.sum())
    }

    /// The deleted clocks of each client, each of them once.
    pub(super) fn deletions(&self) -> Ranges {
        let deleted = self.deleted.iter();
        union(deleted.map(|range| (range.client, range.start..range.end)))
    }

    /// The clocks that have only garbage.
    pub(super) fn garbage(&self) -> impl Iterator<Item = (u64, Range<u64>)> + '_ {
        let steps = self.sections.iter().flat_map(Section::steps);
        let garbage = steps.filter(|(_, step)| step.place == Place::Nowhere);
        garbage.map(|(id, step)| (id.client, id.clock..id.clock + step.len))
    }
}

/// What takes note of the parts of an update, in their order.
pub(super) trait Notes<'a> {
    /// The structs of `client` begin, with this clock.
    fn section(&mut self, client: u64, start: u64);
    /// The next struct of that client.
    fn step(&mut self, step: Step<'a>);
    fn deletion(&mut self, deletion: Deletion);
}

impl<'a> Notes<'a> for UpdateScan<'a> {
    fn section(&mut self, client: u64, start: u64) {
        let steps = Vec::new();
        self.sections.push(Section {
            client,
            start,
            steps,
        });
    }

    fn step(&mut self, step: Step<'a>) {
        self.structs += 1;
        if let Some(section) = self.sections.last_mut() {
            section.steps.push(step);
        }
    }

    fn deletion(&mut self, deletion: Deletion) {
        self.deleted.push(deletion);
    }
}

/// Walks through `bytes`, which hold at most `max_structs` structs and as many deleted ranges.
pub(super) fn scan(bytes: &[u8], max_structs: usize) -> Result<UpdateScan<'_>, Refusal> {
    let mut found = UpdateScan::default();
    walk(bytes, max_structs, &mut found)?;
    Ok(found)
}

/// The same for whoever needs something else of it, or not all of it in memory.
pub(super) fn walk<'a>(
    bytes: &'a [u8],
    max_structs: usize,
    notes: &mut impl Notes<'a>,
) -> Result<(), Refusal> {
    let mut scanner = Scanner {
        reader: Reader::new(bytes),
        max_structs,
        structs: 0,
        notes,
    };
    scanner.sections()?;
    scanner.deleted_ranges()?;
    Ok(scanner.reader.finish()?)
}

struct Scanner<'a, 'n, N> {
    reader: Reader<'a>,
    max_structs: usize,
    structs: usize,
    notes: &'n mut N,
}

/// The low five bits of the byte a struct begins with, and its flags.
mod info {
    pub(super) const KIND: u8 = 0x1f;
    pub(super) const HAS_LEFT: u8 = 0x80;
    pub(super) const HAS_RIGHT: u8 = 0x40;
    pub(super) const HAS_KEY: u8 = 0x20;

    pub(super) const COLLECTED: u8 = 0;
    pub(super) const GAP: u8 = 10;
}

impl<'a, N: Notes<'a>> Scanner<'a, '_, N> {
    fn sections(&mut self) -> Result<(), Refusal> {
        for _ in 0..self.reader.uint()? {
            let count = self.reader.uint()?;
            let client = self.reader.uint()?;
            let start = self.reader.uint()?;
            self.notes.section(client, start);
            self.steps(count, start)?;
        }
        Ok(())
    }

    fn steps(&mut self, count: u64, start: u64) -> Result<(), Refusal> {
        let mut end = start;
        for _ in 0..count {
            self.structs += 1;
            self.check_count(self.structs)?;
            let step = self.step()?;
            end = add_clock(end, step.len)?;
            self.notes.step(step);
        }
        Ok(())
    }

    fn check_count(&self, count: usize) -> Result<(), Refusal> {
        if count > self.max_structs {
            let max = self.max_structs;
            return Err(Refusal::TooManyStructs { max });
        }
        Ok(())
    }

    fn step(&mut self) -> Result<Step<'a>, Refusal> {
        let info = self.reader.byte()?;
        let (holds, place, len) = match info & info::KIND {
            info::COLLECTED => (Holds::Nothing, Place::Nowhere, self.reader.uint()?),
            info::GAP => (Holds::Gap, Place::Nowhere, self.reader.uint()?),
            kind => {
                let place = self.place(info)?;
                let (holds, len) = self.content(kind)?;
                (holds, place, len)
            }
        };
        Ok(Step { len, place, holds })
    }

    fn place(&mut self, info: u8) -> Result<Place, Refusal> {
        let has = |flag: u8| info & flag != 0;
        if has(info::HAS_LEFT) || has(info::HAS_RIGHT) {
            return Ok(Place::Beside {
                left: has(info::HAS_LEFT).then(|| self.id()).transpose()?,
                right: has(info::HAS_RIGHT).then(|| self.id()).transpose()?,
            });
        }
        if self.reader.uint()? == 1 {
            let root = self.reader.string()?;
            if root != ROOT {
                return Err(Refusal::OtherRoot(root.to_owned()));
            }
            if has(info::HAS_KEY) {
                return Err(Refusal::Unsupported("an attribute of the document"));
            }
            return Ok(Place::Root);
        }
        let parent = self.id()?;
        if has(info::HAS_KEY) {
            let attribute = Attribute::of(self.reader.string()?);
            return Ok(Place::Attribute(parent, attribute));
        }
        Ok(Place::In(parent))
    }

    fn id(&mut self) -> Result<Id, WireError> {
        Ok(Id {
            client: self.reader.uint()?,
            clock: self.reader.uint()?,
        })
    }

    /// Reads past what an item holds. Returns what is of interest in it, and its length in clocks.
    fn content(&mut self, kind: u8) -> Result<(Holds<'a>, u64), Refusal> {
        match kind {
            1 => Ok((Holds::Nothing, self.reader.uint()?)),
            2 => Err(Refusal::Unsupported("JSON content")),
            3 => Err(Refusal::Unsupported("binary content")),
            4 => {
                let text = self.reader.string()?;
                Ok((Holds::Text(text), utf16_len(text)))
            }
            5 => Err(Refusal::Unsupported("an object inside text")),
            6 => Ok((Holds::Mark, self.mark()?)),
            7 => Ok((self.nested_type()?, 1)),
            8 => {
                let count = self.reader.uint()?;
                let mut worth = Worth::Anything;
                for _ in 0..count {
                    let value = self.value(0)?;
                    // The last one is what counts, unless one of them is none that anybody may write.
                    if worth != Worth::NoName {
                        worth = value;
                    }
                }
                Ok((Holds::Value(worth), count))
            }
            9 => Err(Refusal::Unsupported("a document inside the document")),
            kind => Err(unknown("kind of content", u64::from(kind)).into()),
        }
    }

    /// The start or the end of a mark: its name, and its value as JSON text.
    fn mark(&mut self) -> Result<u64, Refusal> {
        let name = self.reader.string()?;
        let value: Json = serde_json::from_str(self.reader.string()?)
            .map_err(|error| WireError::InvalidJson(error.to_string()))?;
        if numbers_survive(&value) {
            Ok(1)
        } else {
            Err(Refusal::NumberInMark(name.to_owned()))
        }
    }

    fn nested_type(&mut self) -> Result<Holds<'a>, Refusal> {
        const ELEMENT: u64 = 3;
        const TEXT: u64 = 6;
        match self.reader.uint()? {
            ELEMENT => {
                self.reader.string()?;
                Ok(Holds::Element)
            }
            TEXT => Ok(Holds::TextNode),
            0..=5 => Err(Refusal::Unsupported("a type other than element and text")),
            tag => Err(unknown("nested type", tag).into()),
        }
    }

    /// Reads past one value in lib0's `writeAny`.
    fn value(&mut self, depth: usize) -> Result<Worth<'a>, WireError> {
        if depth > MAX_VALUE_DEPTH {
            return Err(WireError::NestedTooDeeply);
        }
        match self.reader.byte()? {
            // undefined, null, false and true
            127 | 126 | 121 | 120 => {}
            125 => drop(self.reader.int_is_negative()?),
            124 => drop(self.reader.take(size_of::<f32>())?),
            123 | 122 => drop(self.reader.take(size_of::<f64>())?),
            119 => {
                let text = self.reader.string()?;
                return Ok(match BlockId::try_from(text.to_owned()) {
                    Ok(_) => Worth::Name(text),
                    Err(_) => Worth::NoName,
                });
            }
            118 => {
                for _ in 0..self.reader.uint()? {
                    self.reader.string()?;
                    self.value(depth + 1)?;
                }
            }
            117 => {
                for _ in 0..self.reader.uint()? {
                    self.value(depth + 1)?;
                }
            }
            116 => drop(self.reader.buffer()?),
            tag => return Err(unknown("kind of value", u64::from(tag))),
        }
        Ok(Worth::Anything)
    }

    fn deleted_ranges(&mut self) -> Result<(), Refusal> {
        let mut ranges = 0;
        for _ in 0..self.reader.uint()? {
            let client = self.reader.uint()?;
            for _ in 0..self.reader.uint()? {
                let start = self.reader.uint()?;
                let end = add_clock(start, self.reader.uint()?)?;
                if end == start {
                    // Yjs throws on these.
                    return Err(WireError::EmptyDeletion.into());
                }
                ranges += 1;
                self.check_count(ranges)?;
                self.notes.deletion(Deletion { client, start, end });
            }
        }
        Ok(())
    }
}

fn unknown(what: &'static str, tag: u64) -> WireError {
    WireError::UnknownTag { what, tag }
}

fn add_clock(clock: u64, len: u64) -> Result<u64, WireError> {
    clock
        .checked_add(len)
        .filter(|end| *end <= MAX_SAFE_INTEGER)
        .ok_or(WireError::NumberTooLarge)
}

/// How long JavaScript says `text` is, which is what Yjs counts in.
pub(super) fn utf16_len(text: &str) -> u64 {
    // Every character has one byte that does not continue another, and those outside the first
    // plane, which take two units, begin with 0xF0 or above.
    let units = |byte: &u8| u64::from(byte & 0xc0 != 0x80) + u64::from(*byte >= 0xf0);
    text.as_bytes().iter().map(units).sum()
}

/// The engine turns the JSON of a mark into values and back, and that changes some numbers: 2^31
/// comes back as 2147483600. Integers of 32 bits are exact.
fn numbers_survive(value: &Json) -> bool {
    match value {
        Json::Null | Json::Bool(_) | Json::String(_) => true,
        Json::Number(number) => number.as_i64().is_some_and(|n| i32::try_from(n).is_ok()),
        Json::Array(values) => values.iter().all(numbers_survive),
        Json::Object(entries) => entries.values().all(numbers_survive),
    }
}

#[cfg(test)]
#[path = "update_tests.rs"]
mod tests;
