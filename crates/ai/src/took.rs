//! What a call took of which the provider does not say it at the end: it broke off, or it was given up.
//!
//! A provider charges for what it has read and written until then, whether anybody saw a word of it. So whoever counts
//! listens to all that comes, and not only to what is shown.

use std::fmt;
use std::sync::{Mutex, PoisonError};

use crate::chat::Used;
use crate::{Broken, Trouble};

/// About so many bytes are a token. Most have more, so what is guessed is more than it was.
pub const BYTES_OF_A_TOKEN: usize = 3;

/// What comes of an answer while it is written.
#[derive(Clone, Copy)]
pub enum Piece<'a> {
    /// The provider answers: it has read what it was sent. With what it says that this took so far, if it does.
    Begun(Option<Used>),
    /// A piece of the text.
    Text(&'a str),
    /// So many bytes that nobody is shown: thinking, and what the model wants to have looked up.
    Quiet(usize),
}

/// Says what is known when an answer that a provider had agreed to give breaks off: it has read the question, also if
/// no word of the answer has come. What is no answer at all, such as the page of a proxy, says nothing like that.
pub(crate) fn lost(broken: &Broken, hear: &mut (dyn FnMut(Piece<'_>) + Send)) {
    if broken.trouble == Trouble::NotReached {
        hear(Piece::Begun(None));
    }
}

/// Shows how much it is, and none of the text: that is what is on pages.
impl fmt::Debug for Piece<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Begun(said) => write!(f, "Begun({said:?})"),
            Self::Text(text) => write!(f, "Text({} bytes)", text.len()),
            Self::Quiet(bytes) => write!(f, "Quiet({bytes} bytes)"),
        }
    }
}

/// Listens to one call. It outlives the call, so it knows what came of one that was dropped in the middle.
#[derive(Debug, Default)]
pub struct Meter(Mutex<So>);

#[derive(Debug, Clone, Copy, Default)]
struct So {
    has_begun: bool,
    said: Option<Used>,
    bytes: usize,
}

impl Meter {
    pub fn hear(&self, piece: Piece<'_>) {
        let mut so = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        so.has_begun = true;
        match piece {
            Piece::Begun(said) => so.said = said.or(so.said),
            Piece::Text(text) => so.bytes = so.bytes.saturating_add(text.len()),
            Piece::Quiet(bytes) => so.bytes = so.bytes.saturating_add(bytes),
        }
    }

    /// What it took so far, if about `sent` tokens were sent: what the provider has said, and for the rest what it seems
    /// to be. `None` if the provider has not begun to answer.
    #[must_use]
    pub fn took(&self, sent: u32) -> Option<Used> {
        let so = *self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if !so.has_begun {
            return None;
        }
        let wrote = u32::try_from(so.bytes.div_ceil(BYTES_OF_A_TOKEN)).unwrap_or(u32::MAX);
        let said = so.said.unwrap_or_default();
        let has_said_what_it_read = said.input > 0 || said.cached > 0;
        Some(Used {
            input: if has_said_what_it_read {
                said.input
            } else {
                sent
            },
            cached: said.cached,
            output: said.output.max(wrote),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_broken_call_took_is_what_was_said_of_it_and_what_came() {
        let meter = Meter::default();
        assert_eq!(meter.took(900), None);
        meter.hear(Piece::Begun(None));
        let took = |input, cached, output| {
            Some(Used {
                input,
                cached,
                output,
            })
        };
        assert_eq!(meter.took(900), took(900, 0, 0));
        // Thinking is written as well, and nobody sees it.
        meter.hear(Piece::Quiet(3_000));
        meter.hear(Piece::Text("On"));
        assert_eq!(meter.took(900), took(900, 0, 1_001));
        // What the provider says goes before what was guessed, and nothing that it says is less than what came.
        let said = Used {
            input: 700,
            cached: 40,
            output: 1,
        };
        meter.hear(Piece::Begun(Some(said)));
        meter.hear(Piece::Begun(None));
        assert_eq!(meter.took(900), took(700, 40, 1_001));
    }
}
