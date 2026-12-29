//! What one character is to whoever reads a text that its reader did not write: what another site says of
//! itself, and what a model answers after it has read pages.
//!
//! There is one rule for both, here, so that no such text says something to a program that no person sees.

use crate::newtypes::{is_forbidden, is_invisible, is_joiner};

/// How many joiners may stand behind one letter. An emoji of several needs one or two between each pair.
const JOINERS: u8 = 2;

/// What one character is to whoever reads the text.
enum Sign {
    /// White space, or what breaks a line or turns text around: words are parted here.
    Parts,
    Shows,
    /// It shows nothing by itself, and makes one sign of the letters around it.
    Joins,
    /// It shows nothing.
    Nothing,
}

impl Sign {
    fn of(c: char) -> Self {
        if c.is_whitespace() || is_forbidden(c) {
            Self::Parts
        } else if !is_invisible(c) && !is_between_lines(c) {
            Self::Shows
        } else if is_joiner(c) {
            Self::Joins
        } else {
            Self::Nothing
        }
    }
}

/// The three that mark a note between the lines (U+FFF9 to U+FFFB), which show nothing either. The rule of names
/// (`is_invisible`) does not have them, and it stays as it is: what is stored is checked by it again when it is
/// read, so a name that it took once has to pass it for good. This rule has no such past.
fn is_between_lines(c: char) -> bool {
    matches!(c, '\u{fff9}'..='\u{fffb}')
}

/// A character that is left of such a text.
pub(crate) enum Left {
    /// White space, or what breaks a line or turns text around. Whoever takes the text says what stands
    /// there: both are in here, and only one of them is something to keep.
    Parts(char),
    /// It shows, or it is a joiner or a selector behind something that shows.
    Shows(char),
}

/// What is left of `raw` for a reader, in its order. What shows nothing is not among it, such as tag
/// characters, marks of direction and zero width spaces. Only a joiner or a selector behind a letter stays,
/// and not in rows, because emoji and several scripts are written with them.
pub(crate) fn left(raw: &str) -> impl Iterator<Item = Left> + '_ {
    // How many joiners may follow here.
    let mut room = 0;
    raw.chars().filter_map(move |c| match Sign::of(c) {
        Sign::Parts => {
            room = 0;
            Some(Left::Parts(c))
        }
        Sign::Shows => {
            room = JOINERS;
            Some(Left::Shows(c))
        }
        Sign::Joins if room > 0 => {
            room -= 1;
            Some(Left::Shows(c))
        }
        Sign::Joins | Sign::Nothing => None,
    })
}
