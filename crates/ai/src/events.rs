//! A stream of events (`text/event-stream`), as far as chat completions use it: lines that begin with `data:`.

use crate::{Broken, Trouble};

/// The longest line. An answer comes in many small ones.
const LINE: usize = 1 << 20;
/// All of it together, unless somebody says another number.
const ALL: usize = 4 << 20;

/// Puts the pieces of an answer together again.
#[derive(Debug)]
pub(crate) struct Lines {
    /// The beginning of a line whose end has not come.
    open: Vec<u8>,
    seen: usize,
    /// How much of it there may be.
    most: usize,
}

impl Default for Lines {
    fn default() -> Self {
        Self::of_at_most(ALL)
    }
}

impl Lines {
    /// For a stream of up to `most` bytes.
    pub(crate) fn of_at_most(most: usize) -> Self {
        Self {
            open: Vec::new(),
            seen: 0,
            most,
        }
    }

    /// The data of every line that ends in this piece.
    pub(crate) fn take(&mut self, piece: &[u8]) -> Result<Vec<String>, Broken> {
        self.seen += piece.len();
        if self.seen > self.most {
            return Err(Trouble::BadAnswer.into());
        }
        let mut found = Vec::new();
        for part in piece.split_inclusive(|byte| *byte == b'\n') {
            self.open.extend_from_slice(part);
            if self.open.len() > LINE {
                return Err(Trouble::BadAnswer.into());
            }
            if part.ends_with(b"\n") {
                found.extend(data(&std::mem::take(&mut self.open))?);
            }
        }
        Ok(found)
    }

    /// What a server leaves without a line break at its end.
    pub(crate) fn end(self) -> Result<Option<String>, Broken> {
        data(&self.open)
    }
}

/// `None` for a comment, a blank line and whatever else is not data.
fn data(line: &[u8]) -> Result<Option<String>, Broken> {
    let line = std::str::from_utf8(line).map_err(|_error| Trouble::BadAnswer)?;
    let data = line.trim_end().strip_prefix("data:");
    Ok(data.map(|data| data.trim_start().to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_whole_however_it_was_cut() {
        let stream = "data: {\"a\":\"ü\"}\n\n: a comment\nevent: x\r\ndata:b\r\ndata: [DONE]";
        for size in 1..stream.len() {
            let mut lines = Lines::default();
            let mut found = Vec::new();
            for piece in stream.as_bytes().chunks(size) {
                found.extend(lines.take(piece).unwrap());
            }
            found.extend(lines.end().unwrap());
            assert_eq!(found, [r#"{"a":"ü"}"#, "b", "[DONE]"], "{size}");
        }
    }

    #[test]
    fn a_stream_without_an_end_is_given_up() {
        let mut lines = Lines::default();
        let long = vec![b'x'; LINE];
        assert!(lines.take(&long).unwrap().is_empty());
        assert_eq!(lines.take(b"x"), Err(Trouble::BadAnswer.into()));

        let mut lines = Lines::default();
        let short = b"data: x\n".repeat(LINE / 8);
        for _ in 0..4 {
            assert!(!lines.take(&short).unwrap().is_empty());
        }
        assert_eq!(lines.take(b"\n"), Err(Trouble::BadAnswer.into()));
        assert_eq!(
            Lines::default().take(b"data: \xff\n"),
            Err(Trouble::BadAnswer.into())
        );
    }
}
