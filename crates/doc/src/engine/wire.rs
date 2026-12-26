//! The primitive encodings of lib0, which every Yjs format is made of.
//!
//! The reader borrows, allocates nothing and is stricter than lib0 in one way: whoever finishes a
//! message calls [`Reader::finish`], so bytes left over are an error and not ignored.

use std::str::Utf8Error;

use thiserror::Error;

/// The largest integer JavaScript holds exactly. lib0 throws on anything above it, so bytes with
/// a larger one would break every browser they are sent to.
pub const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;

/// Why bytes are not a valid message.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum WireError {
    #[error("the bytes end in the middle of a value")]
    UnexpectedEnd,
    #[error("a number is larger than JavaScript can hold exactly")]
    NumberTooLarge,
    #[error("a string is not valid UTF-8")]
    InvalidUtf8(#[from] Utf8Error),
    #[error("a string is not the JSON it must be: {0}")]
    InvalidJson(String),
    #[error("{0} bytes are left after the end")]
    TrailingBytes(usize),
    #[error("{tag} is not a known {what}")]
    UnknownTag { what: &'static str, tag: u64 },
    #[error("a value is nested too deeply")]
    NestedTooDeeply,
    #[error("a deletion of nothing")]
    EmptyDeletion,
    #[error("client {0} appears twice")]
    DuplicateClient(u64),
}

#[derive(Debug, Clone)]
pub(super) struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        Self { rest: bytes }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.rest.is_empty()
    }

    /// Everything that has not been read.
    pub(super) fn rest(self) -> &'a [u8] {
        self.rest
    }

    pub(super) fn finish(self) -> Result<(), WireError> {
        match self.rest.len() {
            0 => Ok(()),
            left => Err(WireError::TrailingBytes(left)),
        }
    }

    pub(super) fn byte(&mut self) -> Result<u8, WireError> {
        let (first, rest) = self.rest.split_first().ok_or(WireError::UnexpectedEnd)?;
        self.rest = rest;
        Ok(*first)
    }

    pub(super) fn take(&mut self, len: usize) -> Result<&'a [u8], WireError> {
        let (taken, rest) = self
            .rest
            .split_at_checked(len)
            .ok_or(WireError::UnexpectedEnd)?;
        self.rest = rest;
        Ok(taken)
    }

    /// lib0 `readVarUint`: seven bits a byte, lowest first.
    pub(super) fn uint(&mut self) -> Result<u64, WireError> {
        let mut value = 0_u64;
        for shift in (0..=49).step_by(7) {
            let byte = self.byte()?;
            value |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return if value <= MAX_SAFE_INTEGER {
                    Ok(value)
                } else {
                    Err(WireError::NumberTooLarge)
                };
            }
        }
        Err(WireError::NumberTooLarge)
    }

    /// Reads past a lib0 `writeVarInt` and says whether its value is negative.
    pub(super) fn int_is_negative(&mut self) -> Result<bool, WireError> {
        let first = self.byte()?;
        let mut current = first;
        for _ in 0..8 {
            if current < 0x80 {
                return Ok(first & 0x40 != 0);
            }
            current = self.byte()?;
        }
        Err(WireError::NumberTooLarge)
    }

    pub(super) fn buffer(&mut self) -> Result<&'a [u8], WireError> {
        let len = self.uint()?;
        // A length that does not fit `usize` is past the end as well.
        self.take(usize::try_from(len).unwrap_or(usize::MAX))
    }

    pub(super) fn string(&mut self) -> Result<&'a str, WireError> {
        Ok(str::from_utf8(self.buffer()?)?)
    }
}

pub(super) fn write_uint(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let [low, ..] = value.to_le_bytes();
        value >>= 7;
        if value == 0 {
            out.push(low & 0x7f);
            return;
        }
        out.push(low | 0x80);
    }
}

pub(super) fn write_buffer(out: &mut Vec<u8>, bytes: &[u8]) {
    write_uint(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}

#[cfg(test)]
#[path = "wire_tests.rs"]
mod tests;
