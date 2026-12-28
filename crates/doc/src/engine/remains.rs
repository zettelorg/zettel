//! What is left of a text from which parts are taken.

use std::ops::Range;
use std::sync::Arc;

use super::ranges::{add, within, without};
use super::unseen::UnseenText;

/// A piece of [`UnseenText`] from which its author deletes more, or which is put back part by part.
///
/// Twelve bytes can take one letter out of megabytes. So the text itself is never changed and never
/// copied, only what is gone is noted. A clone shares it.
#[derive(Debug, Clone)]
pub struct Remains {
    text: Arc<UnseenText>,
    /// Sorted.
    gone: Vec<Range<u64>>,
    left: u64,
}

impl Remains {
    #[must_use]
    pub fn new(text: UnseenText) -> Self {
        let left = text.clocks.iter().map(|range| range.end - range.start);
        Self {
            left: left.sum(),
            text: Arc::new(text),
            gone: Vec::new(),
        }
    }

    /// As it was in the beginning.
    #[must_use]
    pub fn original(&self) -> &UnseenText {
        &self.text
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.left == 0
    }

    /// Which of these clocks are still in it. Both are sorted.
    #[must_use]
    pub fn among(&self, clocks: &[Range<u64>]) -> Vec<Range<u64>> {
        let parts = self.text.clocks.iter().flat_map(|range| {
            let parts = within(clocks, range);
            without(&parts, &within(&self.gone, range))
        });
        let mut parts: Vec<_> = parts.collect();
        parts.sort_unstable_by_key(|range| range.start);
        parts
    }

    /// Takes these clocks out.
    pub fn take_out(&mut self, clocks: &[Range<u64>]) {
        let parts = self.among(clocks);
        add(&mut self.gone, &parts);
        self.left -= parts.iter().map(|part| part.end - part.start).sum::<u64>();
    }

    /// What is left. This is a copy.
    #[must_use]
    pub fn text(&self) -> UnseenText {
        let mut text = UnseenText::clone(&self.text);
        if !self.gone.is_empty() {
            text.take_out(&self.gone);
        }
        text
    }

    /// Whether it has ever had one of these clocks, which are sorted.
    #[must_use]
    pub fn had(&self, clocks: &[Range<u64>]) -> bool {
        let mut ranges = self.text.clocks.iter();
        ranges.any(|range| !within(clocks, range).is_empty())
    }

    /// Which characters of the original these clocks are, as ranges of UTF-16 units. The clocks are
    /// sorted.
    #[must_use]
    pub fn units(&self, clocks: &[Range<u64>]) -> Vec<Range<u64>> {
        let mut start = 0;
        let mut units = Vec::new();
        for range in &self.text.clocks {
            let parts = within(clocks, range).into_iter();
            let offset = |clock| start + (clock - range.start);
            units.extend(parts.map(|part| offset(part.start)..offset(part.end)));
            start += range.end - range.start;
        }
        units
    }

    /// Roughly the memory that it takes. Clones have the text in common.
    #[must_use]
    pub fn bytes(&self) -> usize {
        const RANGE: usize = size_of::<Range<u64>>();
        self.text.bytes() + self.gone.capacity() * RANGE
    }
}

#[cfg(test)]
#[path = "remains_tests.rs"]
mod tests;
