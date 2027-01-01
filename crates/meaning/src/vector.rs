//! The numbers that stand for what a text says.

use std::fmt;

/// How many numbers a model gives.
pub const NUMBERS: usize = 384;

/// The largest number of a vector, as it is stored.
const MOST: i8 = i8::MAX;

/// A model gave numbers that mean nothing: another count of them, one that is no number, or only zeros.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("these numbers are no direction")]
pub struct NoDirection;

/// What a piece of a page says.
#[derive(Clone, PartialEq)]
pub struct PassageVector(Direction);

/// What somebody looks for. It is compared with a [`PassageVector`] and with nothing else: a model may read the two in
/// different ways, and two passages that are near each other answer no question.
#[derive(Clone, PartialEq)]
pub struct QueryVector(Direction);

impl PassageVector {
    /// # Errors
    ///
    /// Fails if the numbers are no direction.
    pub fn of(numbers: &[f32]) -> Result<Self, NoDirection> {
        Direction::of(numbers).map(Self)
    }

    /// The numbers as they are stored.
    pub(crate) fn stored(&self) -> [u8; NUMBERS] {
        self.0.numbers.map(i8::cast_unsigned)
    }

    /// Nothing if [`Self::stored`] never gives these.
    pub(crate) fn from_stored(stored: &[u8; NUMBERS]) -> Option<Self> {
        Direction::new(stored.map(u8::cast_signed)).map(Self)
    }
}

impl QueryVector {
    /// # Errors
    ///
    /// Fails if the numbers are no direction.
    pub fn of(numbers: &[f32]) -> Result<Self, NoDirection> {
        Direction::of(numbers).map(Self)
    }

    /// How near a passage is to what is looked for: from -1 to 1, and 1 is the same.
    #[must_use]
    pub fn cosine(&self, passage: &PassageVector) -> f32 {
        let pairs = self.0.numbers.iter().zip(&passage.0.numbers);
        product(pairs) / (self.0.length * passage.0.length)
    }
}

impl fmt::Debug for PassageVector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PassageVector(..)")
    }
}

impl fmt::Debug for QueryVector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("QueryVector(..)")
    }
}

#[derive(Clone, PartialEq)]
struct Direction {
    /// The largest of them is [`MOST`] or its opposite.
    numbers: [i8; NUMBERS],
    /// Never zero.
    length: f32,
}

impl Direction {
    fn of(numbers: &[f32]) -> Result<Self, NoDirection> {
        let numbers: &[f32; NUMBERS] = numbers.try_into().map_err(|_error| NoDirection)?;
        let largest = numbers.iter().fold(0_f32, |most, x| most.max(x.abs()));
        if largest == 0.0 || !numbers.iter().all(|x| x.is_finite()) {
            return Err(NoDirection);
        }
        let scaled = numbers.map(|x| nearest(x / largest * f32::from(MOST)));
        Self::new(scaled).ok_or(NoDirection)
    }

    fn new(numbers: [i8; NUMBERS]) -> Option<Self> {
        let largest = numbers.iter().map(|x| x.unsigned_abs()).max();
        (largest == Some(MOST.unsigned_abs())).then(|| Self {
            numbers,
            length: product(numbers.iter().zip(&numbers)).sqrt(),
        })
    }
}

/// Exact: the sum is below 2^24, so an `f32` has every bit of it.
fn product<'a>(pairs: impl Iterator<Item = (&'a i8, &'a i8)>) -> f32 {
    let sum: i32 = pairs.map(|(a, b)| i32::from(*a) * i32::from(*b)).sum();
    sum as f32
}

/// The nearest whole number of one that is between -127 and 127.
fn nearest(x: f32) -> i8 {
    // In a number of this size the last bit counts ones. So adding it rounds, and the last byte is the result.
    const WHOLE: f32 = 12_582_912.0;
    let [last, ..] = (x + WHOLE).to_bits().to_le_bytes();
    last.cast_signed()
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn numbers() -> impl Strategy<Value = Vec<f32>> {
        prop::collection::vec(-1.0_f32..1.0, NUMBERS)
    }

    fn exact(a: &[f32], b: &[f32]) -> f32 {
        let product = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>();
        product(a, b) / (product(a, a).sqrt() * product(b, b).sqrt())
    }

    #[test]
    fn a_number_is_rounded_to_the_nearest() {
        for whole in -127..=127_i8 {
            for part in [-0.49, 0.0, 0.49] {
                assert_eq!(nearest(f32::from(whole) + part), whole);
            }
        }
    }

    #[test]
    fn what_is_no_direction_is_refused() {
        let with = |x: f32| {
            let mut numbers = vec![0.5; NUMBERS];
            numbers[7] = x;
            PassageVector::of(&numbers)
        };
        assert!(with(0.0).is_ok());
        assert!(with(f32::MIN_POSITIVE / 4.0).is_ok());
        assert_eq!(with(f32::NAN), Err(NoDirection));
        assert_eq!(with(f32::INFINITY), Err(NoDirection));
        assert_eq!(QueryVector::of(&[0.0; NUMBERS]), Err(NoDirection));
        assert_eq!(QueryVector::of(&[]), Err(NoDirection));
        assert_eq!(QueryVector::of(&[0.5; NUMBERS + 1]), Err(NoDirection));
    }

    #[test]
    fn a_direction_has_no_length() {
        let numbers: Vec<f32> = (0_i16..384).map(|n| f32::from(n % 17) - 8.0).collect();
        for by in [1e-30, 0.1, 1e30] {
            let longer: Vec<f32> = numbers.iter().map(|x| x * by).collect();
            assert_eq!(PassageVector::of(&longer), PassageVector::of(&numbers));
        }
    }

    #[test]
    fn nobody_reads_the_numbers_in_a_log() {
        let vector = PassageVector::of(&[0.5; NUMBERS]);
        assert_eq!(format!("{vector:?}"), "Ok(PassageVector(..))");
    }

    proptest! {
        #[test]
        fn one_byte_for_a_number_is_enough(a in numbers(), b in numbers()) {
            let near = QueryVector::of(&a).unwrap().cosine(&PassageVector::of(&b).unwrap());
            prop_assert!((near - exact(&a, &b)).abs() < 0.005);
            let same = QueryVector::of(&a).unwrap().cosine(&PassageVector::of(&a).unwrap());
            prop_assert!((same - 1.0).abs() < 1e-6);
        }
    }
}
