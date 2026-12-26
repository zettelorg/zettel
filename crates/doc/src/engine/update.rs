//! A look through an update before anything decodes it.
//!
//! It walks the bytes of a Yjs V1 update once, without building anything from them, and finds what
//! has to be known first: how much there is, what kind of content it brings, and which clocks it
//! covers and needs. It refuses what no editor of ours writes, so the tree can show whatever a
//! document holds.

use std::collections::BTreeMap;

use serde_json::Value as Json;

use super::error::Refusal;
use super::wire::{Reader, WireError};

/// The one root type of a document, the name Tiptap uses unless told otherwise.
pub(super) const ROOT: &str = "default";

/// Nesting inside one attribute value.
const MAX_VALUE_DEPTH: usize = 32;

/// Clocks of one client: from `start` up to `end`, which is not included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Clocks {
    client: u64,
    start: u64,
    end: u64,
}

/// What an update holds.
#[derive(Debug, Default)]
pub(super) struct UpdateScan {
    pub(super) structs: usize,
    pub(super) deleted_ranges: usize,
    /// Whether it brings an element or a text, the only content that can nest deeper.
    pub(super) adds_types: bool,
    /// What it adds, in the order of the bytes. A gap in between starts a new entry.
    added: Vec<Clocks>,
    deleted: Vec<Clocks>,
    /// The highest clock of each client that something in it refers to.
    needs: BTreeMap<u64, u64>,
}

impl UpdateScan {
    pub(super) fn is_empty(&self) -> bool {
        self.structs == 0 && self.deleted_ranges == 0
    }

    /// The clock after the last one of each client that this update adds or deletes. It has taken
    /// effect in full once the document has reached all of them.
    pub(super) fn ends(&self) -> BTreeMap<u64, u64> {
        let mut ends = BTreeMap::new();
        for clocks in self.added.iter().chain(&self.deleted) {
            raise(&mut ends, clocks.client, clocks.end);
        }
        ends
    }

    /// Whether some of it would have to wait in a document that has every clock below `known`.
    pub(super) fn would_wait(&self, known: impl Fn(u64) -> u64) -> bool {
        let mut reached = BTreeMap::new();
        for clocks in &self.added {
            let reach = reached
                .entry(clocks.client)
                .or_insert_with(|| known(clocks.client));
            if clocks.start > *reach {
                return true;
            }
            *reach = clocks.end.max(*reach);
        }
        let reach = |client: u64| {
            let reached = reached.get(&client).copied();
            reached.unwrap_or_else(|| known(client))
        };
        self.needs
            .iter()
            .any(|(client, clock)| *clock >= reach(*client))
            || self
                .deleted
                .iter()
                .any(|clocks| clocks.end > reach(clocks.client))
    }

    /// The deleted clocks of each client as sorted ranges that do not touch.
    pub(super) fn deletions(&self) -> BTreeMap<u64, Vec<(u64, u64)>> {
        let mut sorted = self.deleted.clone();
        sorted.sort_unstable_by_key(|clocks| (clocks.client, clocks.start));
        let mut merged: BTreeMap<u64, Vec<(u64, u64)>> = BTreeMap::new();
        for clocks in sorted.iter().filter(|clocks| clocks.end > clocks.start) {
            let ranges = merged.entry(clocks.client).or_default();
            match ranges.last_mut() {
                Some((_, end)) if *end >= clocks.start => *end = clocks.end.max(*end),
                Some(_) | None => ranges.push((clocks.start, clocks.end)),
            }
        }
        merged
    }
}

fn raise(clocks: &mut BTreeMap<u64, u64>, client: u64, clock: u64) {
    let highest = clocks.entry(client).or_insert(clock);
    *highest = clock.max(*highest);
}

/// Walks through `bytes`, which hold at most `max_structs` structs and as many deleted ranges.
pub(super) fn scan(bytes: &[u8], max_structs: usize) -> Result<UpdateScan, Refusal> {
    let mut scanner = Scanner {
        reader: Reader::new(bytes),
        max_structs,
        found: UpdateScan::default(),
    };
    scanner.structs()?;
    scanner.deleted_ranges()?;
    scanner.reader.finish()?;
    Ok(scanner.found)
}

struct Scanner<'a> {
    reader: Reader<'a>,
    max_structs: usize,
    found: UpdateScan,
}

/// The low five bits of the byte a struct begins with, and its flags.
mod info {
    pub(super) const KIND: u8 = 0x1f;
    pub(super) const HAS_LEFT: u8 = 0x80;
    pub(super) const HAS_RIGHT: u8 = 0x40;
    pub(super) const HAS_KEY: u8 = 0x20;

    pub(super) const COLLECTED: u8 = 0;
    pub(super) const SKIP: u8 = 10;
}

impl Scanner<'_> {
    fn structs(&mut self) -> Result<(), Refusal> {
        for _ in 0..self.reader.uint()? {
            let count = self.reader.uint()?;
            let client = self.reader.uint()?;
            let start = self.reader.uint()?;
            self.client_structs(count, client, start)?;
        }
        Ok(())
    }

    fn client_structs(&mut self, count: u64, client: u64, start: u64) -> Result<(), Refusal> {
        let mut run = Clocks {
            client,
            start,
            end: start,
        };
        for _ in 0..count {
            self.found.structs += 1;
            if self.found.structs > self.max_structs {
                return Err(Refusal::TooManyStructs {
                    max: self.max_structs,
                });
            }
            let info = self.reader.byte()?;
            let len = match info & info::KIND {
                info::COLLECTED | info::SKIP => self.reader.uint()?,
                kind => self.item(info, kind)?,
            };
            let end = add_clock(run.end, len)?;
            if info & info::KIND == info::SKIP {
                self.found.added.push(run);
                run.start = end;
            }
            run.end = end;
        }
        self.found.added.push(run);
        Ok(())
    }

    /// Reads past one item and returns its length in clocks.
    fn item(&mut self, info: u8, kind: u8) -> Result<u64, Refusal> {
        let has = |flag: u8| info & flag != 0;
        for flag in [info::HAS_LEFT, info::HAS_RIGHT] {
            if has(flag) {
                self.reference()?;
            }
        }
        if !has(info::HAS_LEFT) && !has(info::HAS_RIGHT) {
            self.parent(has(info::HAS_KEY))?;
        }
        self.content(kind)
    }

    fn reference(&mut self) -> Result<(), WireError> {
        let client = self.reader.uint()?;
        let clock = self.reader.uint()?;
        raise(&mut self.found.needs, client, clock);
        Ok(())
    }

    fn parent(&mut self, has_key: bool) -> Result<(), Refusal> {
        if self.reader.uint()? == 1 {
            let root = self.reader.string()?;
            if root != ROOT {
                return Err(Refusal::OtherRoot(root.to_owned()));
            }
            if has_key {
                return Err(Refusal::Unsupported("an attribute of the document"));
            }
            return Ok(());
        }
        self.reference()?;
        if has_key {
            self.reader.string()?;
        }
        Ok(())
    }

    fn content(&mut self, kind: u8) -> Result<u64, Refusal> {
        match kind {
            1 => Ok(self.reader.uint()?),
            2 => Err(Refusal::Unsupported("JSON content")),
            3 => Err(Refusal::Unsupported("binary content")),
            4 => Ok(utf16_len(self.reader.string()?)),
            5 => Err(Refusal::Unsupported("an object inside text")),
            6 => self.mark(),
            7 => self.nested_type(),
            8 => {
                let count = self.reader.uint()?;
                for _ in 0..count {
                    self.value(0)?;
                }
                Ok(count)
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

    fn nested_type(&mut self) -> Result<u64, Refusal> {
        const ELEMENT: u64 = 3;
        const TEXT: u64 = 6;
        match self.reader.uint()? {
            ELEMENT => drop(self.reader.string()?),
            TEXT => {}
            0..=5 => return Err(Refusal::Unsupported("a type other than element and text")),
            tag => return Err(unknown("nested type", tag).into()),
        }
        self.found.adds_types = true;
        Ok(1)
    }

    /// Reads past one value in lib0's `writeAny`.
    fn value(&mut self, depth: usize) -> Result<(), WireError> {
        if depth > MAX_VALUE_DEPTH {
            return Err(WireError::NestedTooDeeply);
        }
        match self.reader.byte()? {
            // undefined, null, false and true
            127 | 126 | 121 | 120 => {}
            125 => drop(self.reader.int_is_negative()?),
            124 => drop(self.reader.take(size_of::<f32>())?),
            123 | 122 => drop(self.reader.take(size_of::<f64>())?),
            119 => drop(self.reader.string()?),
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
        Ok(())
    }

    fn deleted_ranges(&mut self) -> Result<(), Refusal> {
        for _ in 0..self.reader.uint()? {
            let client = self.reader.uint()?;
            for _ in 0..self.reader.uint()? {
                let start = self.reader.uint()?;
                let end = add_clock(start, self.reader.uint()?)?;
                self.found.deleted_ranges += 1;
                if self.found.deleted_ranges > self.max_structs {
                    return Err(Refusal::TooManyStructs {
                        max: self.max_structs,
                    });
                }
                self.found.deleted.push(Clocks { client, start, end });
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
        .filter(|end| *end <= super::wire::MAX_SAFE_INTEGER)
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
