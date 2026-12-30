//! Positions among siblings: text that sorts byte by byte, with room for another between any two, so
//! that moving one page writes one row.

use zettel_api::{Position, TextError};

use crate::DbError;

/// Why there is no position between two others. Both callers and rows hold positions made here, so
/// each of these is a bug.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PositionError {
    #[error("the first position does not come before the second")]
    NotOrdered,
    #[error("a position was not made here")]
    Malformed,
    #[error("there is no room left between two positions")]
    TooLong(#[from] TextError),
}

impl From<PositionError> for DbError {
    fn from(error: PositionError) -> Self {
        Self::Internal(error.into())
    }
}

/// How many digits there are: `0-9A-Za-z`, in byte order.
const BASE: u8 = 62;

/// A position after `before` and before `after`; `None` is the end of the list on that side.
///
/// # Errors
///
/// See [`PositionError`].
pub fn between(
    before: Option<&Position>,
    after: Option<&Position>,
) -> Result<Position, PositionError> {
    let before = before.map(Key::read).transpose()?;
    let after = after.map(Key::read).transpose()?;
    let key = match (before, after) {
        (None, None) => Key::zero(),
        (Some(before), None) => before.next(),
        (None, Some(after)) => after.previous(),
        (Some(before), Some(after)) if before < after => before.middle(&after),
        (Some(_), Some(_)) => return Err(PositionError::NotOrdered),
    };
    key.write()
}

/// `count` positions in order, all of them after `before` and before `after`, where `None` is the end of the list on that
/// side. At an end they are what putting one there after the other gives. Between two others they are spread evenly, so
/// that they are hardly longer than one there.
///
/// # Errors
///
/// See [`PositionError`].
pub fn several_between(
    before: Option<&Position>,
    after: Option<&Position>,
    count: usize,
) -> Result<Vec<Position>, PositionError> {
    let before = before.map(Key::read).transpose()?;
    let after = after.map(Key::read).transpose()?;
    let mut keys = Vec::new();
    match (before, after) {
        (None, None) => return sequence(count),
        (Some(before), None) => {
            let next = std::iter::successors(Some(before.next()), |key| Some(key.next()));
            keys.extend(next.take(count));
        }
        (None, Some(after)) => {
            let last = after.previous();
            let previous = std::iter::successors(Some(last), |key| Some(key.previous()));
            keys.extend(previous.take(count));
            keys.reverse();
        }
        (Some(before), Some(after)) if before < after => fill(&before, &after, count, &mut keys),
        (Some(_), Some(_)) => return Err(PositionError::NotOrdered),
    }
    keys.iter().map(Key::write).collect()
}

/// Adds `count` keys between two others to `keys`: the middle one, and each half of the rest on its side of that.
fn fill(low: &Key, high: &Key, count: usize, keys: &mut Vec<Key>) {
    let Some(rest) = count.checked_sub(1) else {
        return;
    };
    let middle = low.middle(high);
    fill(low, &middle, rest / 2, keys);
    keys.push(middle.clone());
    fill(&middle, high, rest - rest / 2, keys);
}

/// The first `count` positions of a fresh list, in order.
///
/// # Errors
///
/// See [`PositionError`].
pub fn sequence(count: usize) -> Result<Vec<Position>, PositionError> {
    std::iter::successors(Some(Key::zero()), |key| Some(key.next()))
        .take(count)
        .map(|key| key.write())
        .collect()
}

/// A position taken apart: a whole number, and a fraction without a `0` at its end. The head says how
/// many digits the number has: `a` one, `b` two, up to `z`; and for the numbers below `a0`, `Z` one,
/// `Y` two, down to `A`. So longer numbers sort where they belong, and the order of the fields is the
/// order of the text.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    head: u8,
    /// The values of the digits, below [`BASE`].
    whole: Vec<u8>,
    /// Likewise.
    fraction: Vec<u8>,
}

/// How many digits follow `head`.
fn width(head: u8) -> Option<usize> {
    match head {
        b'a'..=b'z' => Some(usize::from(head - b'a') + 1),
        b'A'..=b'Z' => Some(usize::from(b'Z' - head) + 1),
        _ => None,
    }
}

fn value(digit: u8) -> Option<u8> {
    match digit {
        b'0'..=b'9' => Some(digit - b'0'),
        b'A'..=b'Z' => Some(digit - b'A' + 10),
        b'a'..=b'z' => Some(digit - b'a' + 36),
        _ => None,
    }
}

fn digit(value: u8) -> char {
    char::from(match value {
        0..10 => b'0' + value,
        10..36 => b'A' + value - 10,
        _ => b'a' + value - 36,
    })
}

impl Key {
    fn zero() -> Self {
        Self::repeated(b'a', 0)
    }

    /// The number with this head whose digits all have this value.
    fn repeated(head: u8, value: u8) -> Self {
        Self {
            head,
            whole: vec![value; width(head).unwrap_or_default()],
            fraction: Vec::new(),
        }
    }

    fn read(position: &Position) -> Result<Self, PositionError> {
        Self::parse(position.as_str().as_bytes()).ok_or(PositionError::Malformed)
    }

    fn parse(text: &[u8]) -> Option<Self> {
        let (head, digits) = text.split_first()?;
        let digits: Option<Vec<u8>> = digits.iter().copied().map(value).collect();
        let digits = digits?;
        let (whole, fraction) = digits.split_at_checked(width(*head)?)?;
        let key = Self {
            head: *head,
            whole: whole.to_vec(),
            fraction: fraction.to_vec(),
        };
        (key.fraction.last() != Some(&0) && !key.is_first()).then_some(key)
    }

    fn write(&self) -> Result<Position, PositionError> {
        let digits = self.whole.iter().chain(&self.fraction);
        let text = std::iter::once(char::from(self.head)).chain(digits.copied().map(digit));
        Ok(Position::try_from(text.collect::<String>())?)
    }

    /// Whether this is the lowest number. It is no position, because nothing would fit before it.
    fn is_first(&self) -> bool {
        *self == Self::repeated(b'A', 0)
    }

    /// The next whole number, or after the last one a larger fraction.
    fn next(&self) -> Self {
        let mut whole = self.whole.clone();
        for value in whole.iter_mut().rev() {
            if *value + 1 < BASE {
                *value += 1;
                return Self {
                    head: self.head,
                    whole,
                    fraction: Vec::new(),
                };
            }
            *value = 0;
        }
        match self.head {
            b'z' => self.with_fraction(middle(&self.fraction, None)),
            b'Z' => Self::zero(),
            head => Self::repeated(head + 1, 0),
        }
    }

    /// The largest whole number below, or a smaller fraction of the first one.
    fn previous(&self) -> Self {
        let number = self.with_fraction(Vec::new());
        if self.fraction.is_empty() {
            let below = number.whole_before();
            return if below.is_first() {
                below.with_fraction(middle(&[], None))
            } else {
                below
            };
        }
        if number.is_first() {
            self.with_fraction(middle(&[], Some(&self.fraction)))
        } else {
            number
        }
    }

    /// The whole number before this one, which is not the first.
    fn whole_before(&self) -> Self {
        let mut whole = self.whole.clone();
        for value in whole.iter_mut().rev() {
            if *value > 0 {
                *value -= 1;
                return Self {
                    head: self.head,
                    whole,
                    fraction: Vec::new(),
                };
            }
            *value = BASE - 1;
        }
        let head = if self.head == b'a' {
            b'Z'
        } else {
            self.head - 1
        };
        Self::repeated(head, BASE - 1)
    }

    /// Between this one and `after`, which is larger.
    fn middle(&self, after: &Self) -> Self {
        if (self.head, &self.whole) == (after.head, &after.whole) {
            return self.with_fraction(middle(&self.fraction, Some(&after.fraction)));
        }
        let next = self.next();
        if next < *after {
            next
        } else {
            self.with_fraction(middle(&self.fraction, None))
        }
    }

    fn with_fraction(&self, fraction: Vec<u8>) -> Self {
        Self {
            fraction,
            ..self.clone()
        }
    }
}

/// A short fraction between `low` and a larger `high`, where `None` is one.
fn middle(low: &[u8], mut high: Option<&[u8]>) -> Vec<u8> {
    let mut found = Vec::new();
    loop {
        let at = found.len();
        let digit = |fraction: &[u8]| fraction.get(at).copied().unwrap_or(0);
        let (below, above) = (digit(low), high.map_or(BASE, digit));
        if above == below {
            found.push(below);
        } else if above - below > 1 {
            found.push((below + above).div_ceil(2));
            return found;
        } else if high.is_some_and(|high| high.len() > at + 1) {
            // `high` cut off here is smaller than `high`.
            found.push(above);
            return found;
        } else {
            // From here on, everything is smaller than `high`.
            found.push(below);
            high = None;
        }
    }
}

#[cfg(test)]
#[path = "position_tests.rs"]
mod tests;
