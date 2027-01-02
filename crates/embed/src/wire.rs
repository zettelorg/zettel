//! As much of Protocol Buffers as it takes to find the parts of an ONNX file without reading them.

use std::fs::File;
use std::io;
use std::ops::Range;
use std::os::unix::fs::FileExt as _;

/// More than any part of the network has that is read whole: the names, the shapes and the operators.
const MOST_READ: u64 = 1 << 20;
/// The number of a field and the length or the number after it, each ten bytes at most.
const HEAD: usize = 20;

#[derive(Debug, thiserror::Error)]
pub(crate) enum WireError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("{0}")]
    Malformed(&'static str),
}

/// Bytes that are read anywhere.
pub(crate) trait Bytes {
    /// Fills `into` with what is at `at`, or fails.
    fn read(&self, into: &mut [u8], at: u64) -> io::Result<()>;
}

impl Bytes for File {
    fn read(&self, into: &mut [u8], at: u64) -> io::Result<()> {
        self.read_exact_at(into, at)
    }
}

/// A field of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Field {
    pub(crate) number: u64,
    pub(crate) value: Value,
    /// All of it, with its number.
    pub(crate) whole: Range<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Value {
    Number(u64),
    /// Where they are.
    Bytes(Range<u64>),
}

/// The fields of the message at a place, one after the other.
pub(crate) struct Fields<'a, B> {
    bytes: &'a B,
    left: Range<u64>,
}

impl<'a, B: Bytes> Fields<'a, B> {
    pub(crate) fn new(bytes: &'a B, message: Range<u64>) -> Self {
        Self {
            bytes,
            left: message,
        }
    }

    /// A length is compared with what is left, so no field is outside of its message, and each is further on.
    fn field(&mut self) -> Result<Field, WireError> {
        let Range { start, end } = self.left;
        let mut head = [0; HEAD];
        let there = usize::try_from(end - start).unwrap_or(HEAD).min(HEAD);
        let head = &mut head[..there];
        self.bytes.read(head, start)?;
        let mut head = Head {
            bytes: head,
            read: 0,
        };
        let key = head.number()?;
        // No message has such a field. Zeros read as very many of them, each of two bytes: in a file that is damaged or has a
        // hole, that could be a hundred million bytes, two at a time.
        if key >> 3 == 0 {
            return Err(WireError::Malformed("a field without a number"));
        }
        let (value, after) = match key & 7 {
            0 => (Value::Number(head.number()?), start + head.read),
            2 => {
                let length = head.number()?;
                let from = start + head.read;
                let to = from.checked_add(length).filter(|to| *to <= end);
                let to = to.ok_or(WireError::Malformed("a field is longer than its message"))?;
                (Value::Bytes(from..to), to)
            }
            _ => return Err(WireError::Malformed("a field of a kind that is not used")),
        };
        self.left.start = after;
        Ok(Field {
            number: key >> 3,
            value,
            whole: start..after,
        })
    }
}

impl<B: Bytes> Iterator for Fields<'_, B> {
    type Item = Result<Field, WireError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.left.is_empty() {
            return None;
        }
        let field = self.field();
        if field.is_err() {
            self.left.start = self.left.end;
        }
        Some(field)
    }
}

struct Head<'a> {
    bytes: &'a [u8],
    read: u64,
}

impl Head<'_> {
    fn number(&mut self) -> Result<u64, WireError> {
        let mut number = 0;
        for shift in (0..64).step_by(7) {
            let (byte, rest) = self
                .bytes
                .split_first()
                .ok_or(WireError::Malformed("it ends in the middle of a number"))?;
            self.bytes = rest;
            self.read += 1;
            number |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(number);
            }
        }
        Err(WireError::Malformed("a number is too long"))
    }
}

/// The bytes at a place, for one that is small.
pub(crate) fn read(bytes: &impl Bytes, at: &Range<u64>) -> Result<Vec<u8>, WireError> {
    let length = at.end - at.start;
    if length > MOST_READ {
        return Err(WireError::Malformed("a part is too large"));
    }
    let mut read = vec![0; usize::try_from(length).unwrap_or_default()];
    bytes.read(&mut read, at.start)?;
    Ok(read)
}

pub(crate) fn write_number(into: &mut Vec<u8>, mut number: u64) {
    loop {
        let [low, ..] = number.to_le_bytes();
        number >>= 7;
        if number == 0 {
            into.push(low & 0x7f);
            return;
        }
        into.push(low | 0x80);
    }
}

pub(crate) fn write_number_field(into: &mut Vec<u8>, field: u64, number: u64) {
    write_number(into, field << 3);
    write_number(into, number);
}

pub(crate) fn write_bytes_field(into: &mut Vec<u8>, field: u64, bytes: &[u8]) {
    write_number(into, field << 3 | 2);
    write_number(into, u64::try_from(bytes.len()).unwrap_or(u64::MAX));
    into.extend_from_slice(bytes);
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Bytes for Vec<u8> {
        fn read(&self, into: &mut [u8], at: u64) -> io::Result<()> {
            let from = usize::try_from(at).ok();
            let there = from.and_then(|from| self.get(from..)?.get(..into.len()));
            into.copy_from_slice(there.ok_or(io::ErrorKind::UnexpectedEof)?);
            Ok(())
        }
    }

    #[test]
    fn what_is_written_is_read() {
        let mut message = Vec::new();
        write_number_field(&mut message, 1, 0);
        write_number_field(&mut message, 200, u64::MAX);
        write_bytes_field(&mut message, 3, &[7; 300]);
        let end = message.len() as u64;
        let fields: Vec<Field> = Fields::new(&message, 0..end).map(Result::unwrap).collect();
        let values: Vec<_> = fields.iter().map(|f| (f.number, f.value.clone())).collect();
        let bytes = Value::Bytes(end - 300..end);
        let expected = [
            (1, Value::Number(0)),
            (200, Value::Number(u64::MAX)),
            (3, bytes),
        ];
        assert_eq!(values, expected);
        assert_eq!(fields[2].whole, end - 303..end);
    }

    #[test]
    fn a_length_leads_nowhere_else() {
        let malformed: [&[u8]; 6] = [
            &[0x0a, 5, 1, 2],
            &[
                0x0a, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 1,
            ],
            &[0x80],
            &[0x08],
            &[0xff; 30],
            &[0x0d, 0, 0, 0, 0],
        ];
        for message in malformed {
            let message = message.to_vec();
            let mut fields = Fields::new(&message, 0..message.len() as u64);
            assert!(fields.next().unwrap().is_err(), "{message:?}");
            assert!(fields.next().is_none());
        }
    }
}
