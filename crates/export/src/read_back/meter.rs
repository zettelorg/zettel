//! How much memory it takes to read JSON, by what comes in. Whatever reads a file for Zettel reads it through here.

use std::cell::{Cell, RefCell};
use std::fmt;
use std::io::{self, ErrorKind, Read};

use serde::de::{DeserializeOwned, DeserializeSeed, Deserializer, IgnoredAny};
use zettel_api::{Person, Tag};

use super::shape::{Counted, Piece, Shape};
use super::{PageNotRead, failed};
use crate::sidecar::{FileRecord, LeftOut, SpaceRecord};

/// What a value takes while it is read. serde keeps the whole of an object that says itself what it is: a name and a value
/// are 64 bytes there. A list that grows is there twice for a moment, and the new one has room for as many again.
const PER_VALUE: usize = 32 * GROWN;

/// What the first entries of an object take, and those of a list: room is made for four of them.
const PER_OBJECT: usize = 5 * 64;
const PER_LIST: usize = 5 * 32;

/// How often a list has room for its items, beside that for what they have themselves.
pub(super) const GROWN: usize = 3;

/// What an item of a list at the top of a file takes once it is there, beside its texts.
const PER_ITEM: usize = 192;
const PER_ITEM_GROWN: usize = GROWN * PER_ITEM;
const _: () = assert!(
    size_of::<FileRecord>() <= PER_ITEM
        && size_of::<SpaceRecord>() <= PER_ITEM
        && size_of::<LeftOut>() <= PER_ITEM
        && size_of::<Person>() <= PER_ITEM
        && size_of::<Tag>() <= PER_ITEM
);

/// A file for Zettel on its way out of an archive, with the memory that may be taken for it. There is no other way to its
/// bytes: only [`Manifest`](crate::Manifest) and [`PageRecord`](crate::PageRecord) read one, and both count what they take.
pub struct Metered<'a> {
    json: &'a mut dyn Read,
    room: PageRoom,
}

/// The memory for reading a file for Zettel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageRoom {
    /// For what is read, once it is there.
    pub kept: usize,
    /// For that and for what is only there while it is read.
    pub all: usize,
    /// Whether there will never be more. Then a page comes without the threads that there is no room for.
    pub is_last: bool,
}

impl PageRoom {
    /// So much for all of it.
    #[must_use]
    pub const fn of(bytes: usize) -> Self {
        Self {
            kept: bytes,
            all: bytes,
            is_last: false,
        }
    }
}

impl<'a> Metered<'a> {
    pub fn new(json: &'a mut dyn Read, room: PageRoom) -> Self {
        Self { json, room }
    }

    pub(super) fn room(&self) -> PageRoom {
        self.room
    }

    pub(super) fn meter<'c>(self, cost: &'c Cost) -> Meter<'c>
    where
        'a: 'c,
    {
        Meter {
            from: self.json,
            cost,
        }
    }

    /// The whole file as one value, and how much memory that takes, about.
    pub(crate) fn whole<T: DeserializeOwned>(self) -> Result<(T, usize), PageNotRead> {
        let cost = Cost::within(self.room);
        let mut meter = self.meter(&cost);
        let read = {
            let mut json = serde_json::Deserializer::from_reader(&mut meter);
            T::deserialize(&mut json).and_then(|value| json.end().map(|()| value))
        };
        match read {
            _ if cost.is_spent() => Err(PageNotRead::NoRoom),
            Err(error) => Err(failed(error)),
            Ok(value) => {
                meter.finish()?;
                Ok((value, cost.all()))
            }
        }
    }
}

impl fmt::Debug for Metered<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Metered")
            .field("room", &self.room)
            .finish_non_exhaustive()
    }
}

/// What has come in so far takes, about.
#[derive(Debug)]
pub(super) struct Cost {
    room: PageRoom,
    /// What is there to stay.
    kept: Cell<usize>,
    /// What is being read, until it is settled what that takes.
    now: Cell<usize>,
    bytes: Cell<usize>,
    /// The bytes of the text that is being read, and those of the longest so far. The reader puts each into one place first,
    /// which grows as a list does and stays.
    run: Cell<usize>,
    longest: Cell<usize>,
    /// What was there before the item that is being read, and the bytes until then.
    item: Cell<(usize, usize)>,
    /// Whether nothing is made of what comes in.
    is_passing: Cell<bool>,
    spent: Cell<bool>,
    shape: RefCell<Shape>,
}

impl Cost {
    pub(super) fn within(room: PageRoom) -> Self {
        Self {
            room,
            kept: Cell::new(0),
            now: Cell::new(0),
            bytes: Cell::new(0),
            run: Cell::new(0),
            longest: Cell::new(0),
            item: Cell::new((0, 0)),
            is_passing: Cell::new(false),
            spent: Cell::new(false),
            shape: RefCell::default(),
        }
    }

    /// Whether there was not enough room.
    pub(super) fn is_spent(&self) -> bool {
        self.spent.get()
    }

    /// How many bytes have come in since it was settled the last time.
    pub(super) fn bytes(&self) -> usize {
        self.bytes.get()
    }

    /// What there was, whether it was read or not.
    pub(super) fn counted(&self) -> Counted {
        self.shape.borrow().counted()
    }

    /// What has come in since the last time takes this from now on.
    pub(super) fn settle(&self, takes: usize) {
        self.kept.set(self.kept.get().saturating_add(takes));
        self.now.set(0);
        self.bytes.set(0);
    }

    fn all(&self) -> usize {
        let text = GROWN.saturating_mul(self.longest.get());
        let there = self.kept.get().saturating_add(self.now.get());
        there.saturating_add(text)
    }

    fn add(&self, byte: u8) {
        let piece = self.shape.borrow_mut().next(byte);
        self.bytes.set(self.bytes.get().saturating_add(1));
        let takes = if self.is_passing.get() {
            match piece {
                // The reader keeps what is open.
                Piece::Object | Piece::Item | Piece::List => GROWN,
                Piece::Run | Piece::Text | Piece::Between | Piece::End | Piece::ItemEnd => 0,
            }
        } else {
            let is_run = piece == Piece::Run;
            self.run.set(if is_run { self.run.get() + 1 } else { 0 });
            self.longest.set(self.longest.get().max(self.run.get()));
            match piece {
                Piece::Item => {
                    self.item.set((self.now.get(), self.bytes.get()));
                    PER_OBJECT
                }
                Piece::Object => PER_OBJECT,
                Piece::List => PER_LIST,
                Piece::Between => PER_VALUE,
                Piece::Run => 1,
                Piece::Text | Piece::End => 0,
                Piece::ItemEnd => return self.item_is_there(),
            }
        };
        self.now.set(self.now.get().saturating_add(takes));
    }

    /// What an item was made from is gone.
    fn item_is_there(&self) {
        let (before, bytes) = self.item.get();
        let bytes = self.bytes.get().saturating_sub(bytes);
        let there = before.saturating_add(bytes);
        self.now.set(there.saturating_add(PER_ITEM_GROWN));
    }

    fn check(&self) -> io::Result<()> {
        if self.all() > self.room.all || self.kept.get() > self.room.kept {
            self.spent.set(true);
            return Err(ErrorKind::OutOfMemory.into());
        }
        Ok(())
    }
}

/// Passes over a value of which nothing is made.
pub(super) struct Skipped<'a>(pub(super) &'a Cost);

impl<'de> DeserializeSeed<'de> for Skipped<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, json: D) -> Result<(), D::Error> {
        let before = (self.0.now.get(), self.0.bytes.get());
        self.0.is_passing.set(true);
        let read = serde::Deserialize::deserialize(json).map(|_: IgnoredAny| ());
        self.0.is_passing.set(false);
        self.0.now.set(before.0);
        self.0.bytes.set(before.1);
        read
    }
}

/// Reads JSON for as long as there is room for it.
pub(super) struct Meter<'a> {
    from: &'a mut dyn Read,
    cost: &'a Cost,
}

impl Meter<'_> {
    /// Reads what is left without making anything of it. Only at its end is it certain that these are the bytes that were
    /// packed.
    pub(super) fn finish(&mut self) -> Result<(), PageNotRead> {
        self.cost.is_passing.set(true);
        let mut buffer = [0_u8; 8 << 10];
        loop {
            let count = match self.from.read(&mut buffer) {
                Ok(0) => return Ok(()),
                Ok(count) => count,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) => return Err(PageNotRead::Read(error)),
            };
            let read = buffer.get(..count).unwrap_or_default();
            read.iter().for_each(|byte| self.cost.add(*byte));
        }
    }
}

impl Read for Meter<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.from.read(buffer)?;
        let read = buffer.get(..count).unwrap_or_default();
        read.iter().for_each(|byte| self.cost.add(*byte));
        self.cost.check()?;
        Ok(count)
    }
}
