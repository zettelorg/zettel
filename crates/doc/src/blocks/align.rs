//! Finds the blocks of a page in another version of it.

use std::collections::{HashMap, HashSet, VecDeque};

use zettel_api::{Block, BlockContent, BlockId, Inline};

use super::lines::{lines, lines_mut};
use super::sequence::{Pair, longest_rise};

/// Which blocks belong together.
pub(super) struct Alignment {
    /// For each wanted block, the one there is.
    pub(super) partner: Vec<Option<usize>>,
    /// The blocks that can stay where they are, in order: as many as possible. The others have to be
    /// removed and put in.
    pub(super) stay: Vec<Pair>,
}

/// Blocks belong together by their id, and those for which that gives nothing by their content. A
/// wanted block without an id, as after reading Markdown, never gets one that another one has.
/// `can_stay` says whether the first block can be turned into the second.
pub(super) fn align(have: &[Block], want: &[Block], can_stay: impl Fn(Pair) -> bool) -> Alignment {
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
    Alignment {
        stay: longest_rise(&matcher.partner),
        partner: matcher.partner,
    }
}

impl Alignment {
    /// Has the blocks with `is_fixed` stay where they are, as many of them as are wanted in the order that they have, and
    /// moves the others around them, however many those are.
    pub(super) fn around(&mut self, is_fixed: impl Fn(usize) -> bool) {
        let fixed = self.partner.iter();
        let fixed = fixed.map(|have| have.filter(|have| is_fixed(*have)));
        let fixed = longest_rise(&fixed.collect::<Vec<_>>());
        if fixed.is_empty() {
            return;
        }
        let ends = [Pair {
            have: usize::MAX,
            want: self.partner.len(),
        }];
        let mut stay = Vec::with_capacity(self.stay.len());
        let mut from = Pair { have: 0, want: 0 };
        for to in fixed.into_iter().chain(ends) {
            // Between two of them, as many as possible.
            let between = self.partner[from.want..to.want].iter();
            let between =
                between.map(|have| have.filter(|have| (from.have..to.have).contains(have)));
            let rise = longest_rise(&between.collect::<Vec<_>>());
            stay.extend(rise.into_iter().map(|pair| Pair {
                want: from.want + pair.want,
                ..pair
            }));
            if to.want == self.partner.len() {
                break;
            }
            stay.push(to);
            from = Pair {
                have: to.have + 1,
                want: to.want + 1,
            };
        }
        self.stay = stay;
    }

    /// The wanted blocks, with those that `is_fixed` in the order that the page has them in: among the places that they
    /// have together.
    pub(super) fn in_their_order(
        &self,
        mut want: Vec<Block>,
        is_fixed: impl Fn(usize) -> bool,
    ) -> Vec<Block> {
        let partners = self.partner.iter().enumerate();
        let fixed = partners.filter_map(|(want, have)| have.map(|have| Pair { have, want }));
        let fixed: Vec<Pair> = fixed.filter(|pair| is_fixed(pair.have)).collect();
        let mut as_there = fixed.clone();
        as_there.sort_by_key(|pair| pair.have);
        let blocks: Vec<Block> = as_there
            .iter()
            .map(|pair| want[pair.want].clone())
            .collect();
        for (pair, block) in fixed.iter().zip(blocks) {
            want[pair.want] = block;
        }
        want
    }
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

    /// Whether no wanted block has the id of `have`.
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
            if self.partner[want].is_some() {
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
pub(super) fn comparable(content: &BlockContent) -> BlockContent {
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
