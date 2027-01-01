//! The numbers that stand for what a text says.

use std::fmt;

use super::made_by::MadeBy;
use super::passages::Passages;
use super::piece::PieceHash;

/// The largest number of a vector, as it is stored.
pub(crate) const MOST: i8 = i8::MAX;

/// A model gave numbers that mean nothing: another count of them, one that is no number, or only zeros.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("these numbers are no direction")]
pub struct NoDirection;

/// What a piece of a page says.
#[derive(Clone, PartialEq)]
pub struct PassageVector(Direction);

/// What somebody looks for. It is compared with what was made of pages and with nothing else: a model may read the two in
/// different ways, and two passages that are near each other answer no question.
#[derive(Clone, PartialEq)]
pub struct QueryVector(Direction);

impl PassageVector {
    /// # Errors
    ///
    /// Fails if the numbers are no direction, or not as many as this model gives.
    pub fn of(made_by: MadeBy, numbers: &[f32]) -> Result<Self, NoDirection> {
        Direction::of(made_by, numbers).map(Self)
    }

    #[must_use]
    pub fn made_by(&self) -> MadeBy {
        self.0.made_by
    }

    pub(crate) fn numbers(&self) -> &[i8] {
        &self.0.numbers
    }

    pub(crate) fn length(&self) -> f32 {
        self.0.length
    }

    /// For numbers that come from a vector, with their length.
    pub(crate) fn again(made_by: MadeBy, numbers: &[i8], length: f32) -> Self {
        let numbers = numbers.into();
        Self(Direction {
            made_by,
            numbers,
            length,
        })
    }
}

impl QueryVector {
    /// # Errors
    ///
    /// Fails if the numbers are no direction, or not as many as this model gives.
    pub fn of(made_by: MadeBy, numbers: &[f32]) -> Result<Self, NoDirection> {
        Direction::of(made_by, numbers).map(Self)
    }

    /// How near a passage is to what is looked for: from -1 to 1, and 1 is the same. `None` if another model has made it, of
    /// which nobody can say how near it is.
    #[must_use]
    pub fn cosine(&self, passage: &PassageVector) -> Option<f32> {
        let (ours, theirs) = (&self.0, &passage.0);
        (ours.made_by == theirs.made_by).then(|| ours.cosine(&theirs.numbers, theirs.length))
    }

    /// The same for all passages of a page, each with what it says. `None` if another model has made them.
    pub fn cosines<'a, K: Copy>(
        &'a self,
        passages: &'a Passages<K>,
    ) -> Option<impl Iterator<Item = (PieceHash<K>, f32)> + 'a> {
        let all = || {
            passages
                .parts()
                .map(|(hash, numbers, length)| (hash, self.0.cosine(numbers, length)))
        };
        (self.0.made_by == passages.made_by()).then(all)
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
    made_by: MadeBy,
    /// As many as that says. The largest of them is [`MOST`] or its opposite.
    numbers: Box<[i8]>,
    /// Never zero.
    length: f32,
}

impl Direction {
    fn of(made_by: MadeBy, numbers: &[f32]) -> Result<Self, NoDirection> {
        let largest = numbers.iter().fold(0_f32, |most, x| most.max(x.abs()));
        let is_right = numbers.len() == made_by.size().numbers();
        if !is_right || largest == 0.0 || !numbers.iter().all(|x| x.is_finite()) {
            return Err(NoDirection);
        }
        let scaled = numbers
            .iter()
            .map(|x| nearest(x / largest * f32::from(MOST)));
        let numbers: Box<[i8]> = scaled.collect();
        let length = length_of(numbers.iter().copied()).ok_or(NoDirection)?;
        Ok(Self {
            made_by,
            numbers,
            length,
        })
    }

    fn cosine(&self, numbers: &[i8], length: f32) -> f32 {
        product(&self.numbers, numbers) / (self.length * length)
    }
}

/// Nothing if no vector has these numbers.
pub(crate) fn length_of(numbers: impl Iterator<Item = i8>) -> Option<f32> {
    let (mut largest, mut sum) = (0, 0_i32);
    for x in numbers {
        largest = largest.max(x.unsigned_abs());
        sum += i32::from(x) * i32::from(x);
    }
    (largest == MOST.unsigned_abs()).then(|| (sum as f32).sqrt())
}

/// The sum is below 2^26, so at most the last two bits of it are lost in an `f32`, and none for a thousand numbers.
fn product(a: &[i8], b: &[i8]) -> f32 {
    let pairs = a.iter().zip(b);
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

    use super::super::made_by::Size;
    use super::*;

    fn of(size: usize) -> MadeBy {
        MadeBy::model(Size::new(size).unwrap(), &["a model"])
    }

    fn numbers(size: usize) -> impl Strategy<Value = Vec<f32>> {
        prop::collection::vec(-1.0_f32..1.0, size)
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
            let mut numbers = vec![0.5; 384];
            numbers[7] = x;
            PassageVector::of(of(384), &numbers)
        };
        assert!(with(0.0).is_ok());
        assert!(with(f32::MIN_POSITIVE / 4.0).is_ok());
        assert_eq!(with(f32::NAN), Err(NoDirection));
        assert_eq!(with(f32::INFINITY), Err(NoDirection));
        for wrong in [vec![0.0; 384], vec![], vec![0.5; 385], vec![0.5; 383]] {
            assert_eq!(QueryVector::of(of(384), &wrong), Err(NoDirection));
        }
    }

    #[test]
    fn a_direction_has_no_length() {
        let numbers: Vec<f32> = (0_i16..384).map(|n| f32::from(n % 17) - 8.0).collect();
        for by in [1e-30, 0.1, 1e30] {
            let longer: Vec<f32> = numbers.iter().map(|x| x * by).collect();
            assert_eq!(
                PassageVector::of(of(384), &longer),
                PassageVector::of(of(384), &numbers)
            );
        }
    }

    /// Two models can give as many numbers, and one model can be asked in two ways.
    #[test]
    fn nobody_can_say_how_near_the_numbers_of_two_models_are() {
        let one = vec![0.5; 768];
        let (this, other) = (
            of(768),
            MadeBy::model(Size::new(768).unwrap(), &["another"]),
        );
        let asked = QueryVector::of(this, &one).unwrap();
        let passage = |made_by: MadeBy| {
            let numbers = vec![0.5; made_by.size().numbers()];
            PassageVector::of(made_by, &numbers).unwrap()
        };
        assert!(asked.cosine(&passage(this)) > Some(0.999));
        for made_by in [other, of(384), of(1_024)] {
            assert_eq!(asked.cosine(&passage(made_by)), None);
        }
    }

    #[test]
    fn nobody_reads_the_numbers_in_a_log() {
        let vector = PassageVector::of(of(384), &[0.5; 384]);
        assert_eq!(format!("{vector:?}"), "Ok(PassageVector(..))");
    }

    proptest! {
        #[test]
        fn one_byte_for_a_number_is_enough(
            (a, b) in prop_oneof![Just(384), Just(1_024), Just(4_096)].prop_flat_map(|size| (numbers(size), numbers(size))),
        ) {
            let made_by = of(a.len());
            let asked = QueryVector::of(made_by, &a).unwrap();
            let near = asked.cosine(&PassageVector::of(made_by, &b).unwrap()).unwrap();
            prop_assert!((near - exact(&a, &b)).abs() < 0.005);
            let same = asked.cosine(&PassageVector::of(made_by, &a).unwrap()).unwrap();
            prop_assert!((same - 1.0).abs() < 1e-5);
        }
    }
}
