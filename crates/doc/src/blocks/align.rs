//! Finds the blocks of a page in another version of it.

use std::collections::{HashMap, HashSet, VecDeque};

use zettel_api::{Block, BlockContent, BlockId, Inline};

use super::lines::{lines, lines_mut};

/// The same block, by its index in the page as it is and as it is wanted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Pair {
    pub(super) have: usize,
    pub(super) want: usize,
}

/// The blocks that can stay where they are, in order: as many as possible. The others have to be
/// removed and put in.
///
/// Blocks belong together by their id. A wanted block without one, as after reading Markdown,
/// belongs to one that has the same content, if no other wanted block has the id of that one. `can_stay` says whether the first block can be turned
/// into the second.
pub(super) fn align(have: &[Block], want: &[Block], can_stay: impl Fn(Pair) -> bool) -> Vec<Pair> {
    let mut matcher = Matcher {
        have,
        want,
        can_stay,
        wanted_ids: want.iter().filter_map(|block| block.id.as_ref()).collect(),
        partner: vec![None; want.len()],
        taken: vec![false; have.len()],
    };
    matcher.match_ends();
    matcher.match_ids();
    matcher.match_contents();
    longest_rise(&matcher.partner)
}

struct Matcher<'a, F> {
    have: &'a [Block],
    want: &'a [Block],
    can_stay: F,
    wanted_ids: HashSet<&'a BlockId>,
    /// For each wanted block, the one there is.
    partner: Vec<Option<usize>>,
    taken: Vec<bool>,
}

impl<F: Fn(Pair) -> bool> Matcher<'_, F> {
    fn pair(&mut self, have: usize, want: usize) {
        self.partner[want] = Some(have);
        self.taken[have] = true;
    }

    /// Whether a block that is wanted without an id can have that of `have`.
    fn is_free(&self, have: &Block) -> bool {
        have.id
            .as_ref()
            .is_none_or(|id| !self.wanted_ids.contains(id))
    }

    fn is_same(&self, pair: Pair) -> bool {
        let (have, want) = (&self.have[pair.have], &self.want[pair.want]);
        let has_id = match &want.id {
            Some(_) => have.id == want.id,
            None => self.is_free(have),
        };
        has_id && comparable(&have.content) == comparable(&want.content) && (self.can_stay)(pair)
    }

    /// Equal blocks at the top and at the bottom. That is most of the page, usually, and it keeps
    /// one new block among many equal ones, such as empty paragraphs, from moving all of them.
    fn match_ends(&mut self) {
        let (have, want) = (self.have.len(), self.want.len());
        let shorter = have.min(want);
        let is_same = |have, want| self.is_same(Pair { have, want });
        let top = (0..shorter).take_while(|&n| is_same(n, n)).count();
        let rest = 1..=shorter - top;
        let bottom = rest.take_while(|n| is_same(have - n, want - n)).count();

        for index in 0..top {
            self.pair(index, index);
        }
        for index in 1..=bottom {
            self.pair(have - index, want - index);
        }
    }

    fn match_ids(&mut self) {
        let mut by_id = HashMap::new();
        for (index, block) in self.have.iter().enumerate().rev() {
            if let Some(id) = &block.id
                && !self.taken[index]
            {
                by_id.insert(id, index);
            }
        }
        for (want, block) in self.want.iter().enumerate() {
            let partner = block.id.as_ref().and_then(|id| by_id.get(id));
            if let Some(&have) = partner
                && self.partner[want].is_none()
                && !self.taken[have]
                && (self.can_stay)(Pair { have, want })
            {
                self.pair(have, want);
            }
        }
    }

    fn match_contents(&mut self) {
        let mut by_content: HashMap<BlockContent, VecDeque<usize>> = HashMap::new();
        for (index, block) in self.have.iter().enumerate() {
            if !self.taken[index] && self.is_free(block) {
                let same = by_content.entry(comparable(&block.content)).or_default();
                same.push_back(index);
            }
        }
        for (want, block) in self.want.iter().enumerate() {
            if block.id.is_some() || self.partner[want].is_some() {
                continue;
            }
            let same = by_content.get_mut(&comparable(&block.content));
            if let Some(have) = same.and_then(VecDeque::pop_front)
                && (self.can_stay)(Pair { have, want })
            {
                self.pair(have, want);
            }
        }
    }
}

/// The content without the ids of mentions, which Markdown does not have.
fn comparable(content: &BlockContent) -> BlockContent {
    let mut content = content.clone();
    for line in lines_mut(&mut content) {
        for inline in line {
            if let Inline::Mention { id, .. } = inline {
                *id = None;
            }
        }
    }
    content
}

/// The most pairs that are in the same order on both sides.
fn longest_rise(partner: &[Option<usize>]) -> Vec<Pair> {
    let pairs: Vec<Pair> = partner
        .iter()
        .enumerate()
        .filter_map(|(want, have)| have.map(|have| Pair { have, want }))
        .collect();
    // For each length, the pair on which a rise of that length ends lowest.
    let mut ends: Vec<usize> = Vec::new();
    let mut before: Vec<Option<usize>> = Vec::with_capacity(pairs.len());
    for (index, pair) in pairs.iter().enumerate() {
        let length = ends.partition_point(|&end| pairs[end].have < pair.have);
        before.push(length.checked_sub(1).map(|shorter| ends[shorter]));
        match ends.get_mut(length) {
            Some(end) => *end = index,
            None => ends.push(index),
        }
    }
    let mut rise = Vec::with_capacity(ends.len());
    let mut next = ends.last().copied();
    while let Some(index) = next {
        rise.push(pairs[index]);
        next = before[index];
    }
    rise.reverse();
    rise
}

/// Gives mentions without an id the id that the same mention has.
pub(super) fn adopt_mention_ids(want: &mut BlockContent, have: &BlockContent) {
    for (want, have) in lines_mut(want).into_iter().zip(lines(have)) {
        for (want, have) in want.iter_mut().zip(have) {
            if let (
                Inline::Mention { id, user_id },
                Inline::Mention {
                    id: known,
                    user_id: same,
                },
            ) = (want, have)
                && id.is_none()
                && user_id == same
            {
                id.clone_from(known);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rise(partner: &[Option<usize>]) -> Vec<(usize, usize)> {
        let rise = longest_rise(partner).into_iter();
        rise.map(|pair| (pair.have, pair.want)).collect()
    }

    #[test]
    fn the_longest_rise_moves_as_few_as_possible() {
        assert_eq!(rise(&[]), []);
        assert_eq!(rise(&[None, None]), []);
        // The last one moved to the top.
        assert_eq!(
            rise(&[Some(3), Some(0), None, Some(1), Some(2)]),
            [(0, 1), (1, 3), (2, 4)]
        );
        assert_eq!(rise(&[Some(2), Some(1), Some(0)]).len(), 1);
    }
}
