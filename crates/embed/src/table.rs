//! The numbers of each word, which stay on the disk.

use std::io;

use super::graph::{COLUMNS, ROWS};
use super::wire::Bytes;

const WIDTH: usize = 384;

/// The table of the words, in the file of the model.
#[derive(Debug)]
pub(crate) struct Table<B> {
    file: B,
    /// Where the numbers begin.
    numbers: u64,
    /// Where the scales begin.
    scales: u64,
}

impl<B: Bytes> Table<B> {
    pub(crate) fn new(file: B, numbers: u64, scales: u64) -> Self {
        Self {
            file,
            numbers,
            scales,
        }
    }

    /// The rows of these words, one after the other.
    pub(crate) fn rows(&self, words: &[u32]) -> io::Result<Vec<f32>> {
        let mut rows = Vec::with_capacity(words.len() * WIDTH);
        for word in words {
            let word = u64::from(*word);
            if word >= ROWS {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            let mut scale = [0; 4];
            self.file.read(&mut scale, self.scales + word * 4)?;
            let scale = f32::from_le_bytes(scale);
            let mut row = [0; WIDTH];
            self.file.read(&mut row, self.numbers + word * COLUMNS)?;
            rows.extend(row.iter().map(|x| f32::from(x.cast_signed()) * scale));
        }
        Ok(rows)
    }
}
