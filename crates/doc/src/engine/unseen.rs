//! Finds the characters that an update kills without its author knowing of them.
//!
//! An update names everything its author deleted. When somebody deletes a block in which another
//! person has typed meanwhile, the block takes that text with it, and the update does not name it:
//! nobody has decided to delete it. The same happens to text that arrives for a block that is gone.

use std::collections::BTreeMap;
use std::ops::Range;

use super::client::ClientId;
use super::update::{Holds, Place, Section, UpdateScan};

/// Clocks by client, sorted, in ranges that do not touch.
pub(super) type Ranges = BTreeMap<u64, Vec<Range<u64>>>;

/// What an update killed although nobody decided so, by the client that wrote it and the clocks it
/// has. There are values of attributes among it that were set by two people at once, so a few of
/// these ranges turn out to have no text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnseenRanges(pub(super) Ranges);

impl UnseenRanges {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whose they are.
    pub fn clients(&self) -> impl Iterator<Item = ClientId> {
        self.0.keys().filter_map(|client| ClientId::new(*client))
    }

    /// `deleted` is all that has gone. `sent` is the update as it came, and `applied` what the
    /// document made of it, if that is something else.
    pub(super) fn find(
        mut deleted: Ranges,
        sent: &UpdateScan<'_>,
        applied: Option<&UpdateScan<'_>>,
    ) -> Self {
        if let Some(applied) = applied {
            add_dead_on_arrival(&mut deleted, sent, applied);
        }
        if !deleted.is_empty() {
            let named = sent.deletions();
            for (client, ranges) in &mut deleted {
                if let Some(named) = named.get(client) {
                    *ranges = without(ranges, named);
                }
            }
            deleted.retain(|_, ranges| !ranges.is_empty());
        }
        Self(deleted)
    }
}

/// Adds the text that was sent and of which nothing came. The document has it as collected garbage.
fn add_dead_on_arrival(dead: &mut Ranges, sent: &UpdateScan<'_>, applied: &UpdateScan<'_>) {
    let nothing = |section: &Section<'_>| -> Vec<Range<u64>> {
        let steps = section.steps();
        let nothing = steps.filter(|(_, step)| step.place == Place::Nowhere);
        nothing
            .map(|(id, step)| id.clock..id.clock + step.len)
            .collect()
    };
    for section in &applied.sections {
        let nothing = nothing(section);
        let sent = sent.sections.iter().filter(|s| s.client == section.client);
        let text = sent.flat_map(|section| section.steps());
        let text = text.filter(|(_, step)| matches!(step.holds, Holds::Text(_)));
        let text: Vec<_> = text
            .map(|(id, step)| id.clock..id.clock + step.len)
            .collect();
        let alive = without(&text, &nothing);
        let gone = without(&text, &alive);
        if !gone.is_empty() {
            let ranges = dead.entry(section.client).or_default();
            ranges.extend(gone);
            ranges.sort_unstable_by_key(|range| range.start);
        }
    }
}

/// `ranges` without the clocks in `others`. Both are sorted.
fn without(ranges: &[Range<u64>], others: &[Range<u64>]) -> Vec<Range<u64>> {
    let mut left = Vec::new();
    let mut others = others.iter().peekable();
    for range in ranges {
        let mut start = range.start;
        while let Some(other) = others.next_if(|other| other.end <= range.end) {
            left.push(start..other.start);
            start = other.end.max(start);
        }
        let end = others
            .peek()
            .map_or(range.end, |other| other.start.min(range.end));
        left.push(start..end);
    }
    left.retain(|range| !range.is_empty());
    left
}

#[cfg(test)]
#[path = "unseen_tests.rs"]
mod tests;
