//! How much memory it takes to read JSON, by what comes in.

use std::cell::Cell;
use std::io::{self, ErrorKind, Read};

use super::PageRoom;

/// What a value takes while it is read: serde keeps the whole of an object that says itself what it is, with room for as
/// many again in each list.
const PER_VALUE: usize = 64;

/// What the first entries of an object take, and those of a list: room is made for four of them.
const PER_OBJECT: usize = 5 * PER_VALUE;
const PER_LIST: usize = 5 * PER_VALUE / 2;

/// A text is there twice for a moment.
const PER_BYTE: usize = 2;

/// What has come in so far takes, about.
#[derive(Debug)]
pub(super) struct Cost {
    room: PageRoom,
    /// What is there to stay.
    kept: Cell<usize>,
    /// What is being read, until it is settled what that takes.
    now: Cell<usize>,
    bytes: Cell<usize>,
    spent: Cell<bool>,
}

impl Cost {
    pub(super) fn within(room: PageRoom) -> Self {
        Self {
            room,
            kept: Cell::new(0),
            now: Cell::new(0),
            bytes: Cell::new(0),
            spent: Cell::new(false),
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

    /// What has come in since the last time takes this from now on.
    pub(super) fn settle(&self, takes: usize) {
        self.kept.set(self.kept.get().saturating_add(takes));
        self.now.set(0);
        self.bytes.set(0);
    }

    fn add(&self, bytes: usize, takes: usize) -> io::Result<()> {
        self.bytes.set(self.bytes.get().saturating_add(bytes));
        self.now.set(self.now.get().saturating_add(takes));
        let all = self.kept.get().saturating_add(self.now.get());
        if all > self.room.all || self.kept.get() > self.room.kept {
            self.spent.set(true);
            return Err(ErrorKind::OutOfMemory.into());
        }
        Ok(())
    }
}

/// Reads JSON for as long as there is room for it.
pub(super) struct Meter<'a, R> {
    from: R,
    cost: &'a Cost,
    is_in_text: bool,
    is_escaped: bool,
}

impl<'a, R> Meter<'a, R> {
    pub(super) fn new(from: R, cost: &'a Cost) -> Self {
        Self {
            from,
            cost,
            is_in_text: false,
            is_escaped: false,
        }
    }

    /// What this byte adds.
    fn takes(&mut self, byte: u8) -> usize {
        if self.is_in_text {
            self.is_in_text = self.is_escaped || byte != b'"';
            self.is_escaped = !self.is_escaped && byte == b'\\';
            return PER_BYTE;
        }
        self.is_in_text = byte == b'"';
        match byte {
            b'{' => PER_OBJECT,
            b'[' => PER_LIST,
            b',' | b':' => PER_VALUE,
            _ => PER_BYTE,
        }
    }
}

impl<R: Read> Read for Meter<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.from.read(buffer)?;
        let read = buffer.get(..count).unwrap_or_default();
        let takes = read.iter().map(|byte| self.takes(*byte)).sum();
        self.cost.add(count, takes)?;
        Ok(count)
    }
}
