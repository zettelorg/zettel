//! A small random generator, so that a corpus depends on its seed alone and never on a crate version.

/// The bits of a number in `0..1`.
const BITS: u32 = 53;

#[derive(Debug, Clone)]
pub struct Random(u64);

impl Random {
    /// A generator of its own for item `index`, so that any page can be made without the others.
    #[must_use]
    pub fn for_item(seed: u64, index: u64) -> Self {
        // Mixed twice: neighbouring items would otherwise get the same numbers, shifted by one.
        let item = Self(index).number();
        Self(Self(seed ^ item).number())
    }

    /// SplitMix64.
    pub fn number(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn bits(&mut self) -> u64 {
        self.number() >> (u64::BITS - BITS)
    }

    /// In `0..1`.
    pub fn unit(&mut self) -> f64 {
        let bits = self.bits();
        let [high, low] = [bits >> 32, bits & u64::from(u32::MAX)]
            .map(|half| u32::try_from(half).map_or(0.0, f64::from));
        (high * 2.0_f64.powi(32) + low) * 0.5_f64.powi(53)
    }

    /// In `0..n`, or 0 if there is nothing below `n`.
    pub fn below(&mut self, n: u32) -> u32 {
        let scaled = (u128::from(self.bits()) * u128::from(n)) >> BITS;
        u32::try_from(scaled).unwrap_or_default()
    }

    pub fn chance(&mut self, probability: f64) -> bool {
        self.unit() < probability
    }

    /// One of the items. There has to be one.
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        let count = u32::try_from(items.len()).unwrap_or(u32::MAX);
        &items[index(self.below(count))]
    }

    /// Standard normal (Box and Muller).
    pub fn normal(&mut self) -> f64 {
        let radius = (-2.0 * (1.0 - self.unit()).ln()).sqrt();
        radius * (std::f64::consts::TAU * self.unit()).cos()
    }
}

/// `number` as a place in a list.
#[must_use]
pub fn index(number: u32) -> usize {
    usize::try_from(number).unwrap_or(usize::MAX)
}

/// The whole part of a number that is not negative.
#[must_use]
pub fn whole_part(number: f64) -> u32 {
    let mut whole = 0;
    for bit in (0..u32::BITS).rev() {
        let next = whole | 1 << bit;
        if f64::from(next) <= number {
            whole = next;
        }
    }
    whole
}

/// Words with Zipf-Mandelbrot frequencies: the word of rank `r` has weight `1 / (r + shift)^slope`.
#[derive(Debug)]
pub struct Zipf {
    words: Vec<String>,
    cumulative: Vec<f64>,
}

impl Zipf {
    #[must_use]
    pub fn new(words: Vec<String>, slope: f64, shift: f64) -> Self {
        let mut total = 0.0;
        let ranks = (0_u32..).zip(&words).map(|(rank, _)| f64::from(rank));
        let cumulative = ranks.map(|rank| {
            total += (rank + 1.0 + shift).powf(-slope);
            total
        });
        Self {
            cumulative: cumulative.collect(),
            words,
        }
    }

    pub fn draw(&self, random: &mut Random) -> &str {
        let total = self.cumulative.last().copied().unwrap_or_default();
        let wanted = random.unit() * total;
        let at = self.cumulative.partition_point(|sum| *sum < wanted);
        self.words
            .get(at)
            .or(self.words.last())
            .map_or("", String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_parts_are_rounded_down() {
        for (number, whole) in [
            (0.0, 0),
            (0.99, 0),
            (1.0, 1),
            (4_000.7, 4_000),
            (1e99, u32::MAX),
        ] {
            assert_eq!(whole_part(number), whole);
        }
    }

    #[test]
    fn the_same_seed_gives_the_same_numbers() {
        let numbers = |item| {
            let mut random = Random::for_item(1, item);
            [
                random.below(1_000),
                random.below(1_000),
                whole_part(random.unit() * 1_000.0),
            ]
        };
        assert_eq!(numbers(7), numbers(7));
        assert_ne!(numbers(7), numbers(8));
    }
}
