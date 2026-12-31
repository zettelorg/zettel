//! The mentions that the text of a page has.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use zettel_api::{Block, BlockId, Inline, UserId};

use super::lines::{lines, lines_mut};

/// A mention in the text of a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mentioned {
    /// By which the page knows it, wherever it is moved.
    pub id: BlockId,
    pub user: UserId,
}

/// Every mention of these blocks that has an id, in their order. Each id is there once: of two mentions with the same
/// one, which a merge can leave, the first counts.
#[must_use]
pub fn mentioned(blocks: &[Block]) -> Vec<Mentioned> {
    let mut seen = BTreeSet::new();
    let inlines = blocks.iter().flat_map(|block| lines(&block.content));
    let mentions = inlines.flatten().filter_map(|inline| match inline {
        Inline::Mention {
            id: Some(id),
            user_id,
        } => Some((id, *user_id)),
        Inline::Mention { id: None, .. }
        | Inline::Text { .. }
        | Inline::LineBreak
        | Inline::PageLink { .. } => None,
    });
    let first = mentions.filter(|(id, _)| seen.insert(*id));
    let first = first.map(|(id, user)| Mentioned {
        id: id.clone(),
        user,
    });
    first.collect()
}

/// Gives the mentions of `want` that have no id those of `have` that nothing in `want` has: of the same person, and in
/// the order of the page. A program writes a text without ids, so for it a mention that stands elsewhere now is the
/// one that was there: whoever it names was told of it.
pub(super) fn adopt_moved_mentions(want: &mut [Block], have: &[Block]) {
    let taken = mentioned(want);
    let taken: HashSet<&BlockId> = taken.iter().map(|it| &it.id).collect();
    let mut left: HashMap<UserId, VecDeque<BlockId>> = HashMap::new();
    for Mentioned { id, user } in mentioned(have) {
        if !taken.contains(&id) {
            left.entry(user).or_default().push_back(id);
        }
    }
    let lines = want
        .iter_mut()
        .flat_map(|block| lines_mut(&mut block.content));
    for inline in lines.flatten() {
        if let Inline::Mention {
            id: id @ None,
            user_id,
        } = inline
        {
            *id = left.get_mut(user_id).and_then(VecDeque::pop_front);
        }
    }
}

#[cfg(test)]
#[path = "mentioned_tests.rs"]
mod tests;
