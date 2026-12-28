//! What is different between two versions of a page, block by block.

use zettel_api::{Block, BlockChange, BlockContent};

use super::align::{Alignment, align, comparable};
use super::outline::canonical;
use super::sequence::{Pair, between};

/// What has become of a block, by its index in the older and in the newer version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fate {
    Same(Pair),
    Changed(Pair),
    Moved(Pair),
    Added { want: usize },
    Removed { have: usize },
}

/// What has become of each block, from top to bottom: all of the newer version, and between them those that only the
/// older one has, where they were. Both have to be in their one form.
///
/// Blocks belong together as for [`replace()`](super::replace()), so whatever is made of this says the same as what
/// happens to the page.
pub(super) fn fates(have: &[Block], want: &[Block]) -> Vec<Fate> {
    let Alignment { partner, stay } = align(have, want, |_| true);
    let mut is_gone = vec![true; have.len()];
    for have in partner.iter().flatten() {
        is_gone[*have] = false;
    }
    let paired = |pair: Pair, same: fn(Pair) -> Fate| {
        if is_same(&have[pair.have], &want[pair.want]) {
            same(pair)
        } else {
            Fate::Changed(pair)
        }
    };
    let mut fates = Vec::with_capacity(want.len());
    let ends = stay.iter().copied().map(Some).chain([None]);
    for ((old, new), stays) in between(&stay, have.len(), want.len()).into_iter().zip(ends) {
        let removed = old.filter(|have| is_gone[*have]);
        fates.extend(removed.map(|have| Fate::Removed { have }));
        fates.extend(new.map(|want| match partner[want] {
            Some(have) => paired(Pair { have, want }, Fate::Moved),
            None => Fate::Added { want },
        }));
        fates.extend(stays.map(|pair| paired(pair, Fate::Same)));
    }
    fates
}

fn is_same(have: &Block, want: &Block) -> bool {
    have.indent == want.indent && comparable(&have.content) == comparable(&want.content)
}

/// What has become of `older` in `newer`.
#[must_use]
pub fn compare(older: &[Block], newer: &[Block]) -> Vec<BlockChange> {
    let (mut have, mut want) = (canonical(older), canonical(newer));
    let fates = fates(&have, &want);
    // Each of them is in the list once, so it goes there and is not copied.
    let change = |fate| match fate {
        Fate::Same(Pair { want: at, .. }) => BlockChange::Same {
            block: take(&mut want[at]),
        },
        Fate::Changed(pair) => BlockChange::Changed {
            before: take(&mut have[pair.have]),
            after: take(&mut want[pair.want]),
        },
        Fate::Moved(Pair { want: at, .. }) => BlockChange::Moved {
            block: take(&mut want[at]),
        },
        Fate::Added { want: at } => BlockChange::Added {
            block: take(&mut want[at]),
        },
        Fate::Removed { have: at } => BlockChange::Removed {
            block: take(&mut have[at]),
        },
    };
    fates.into_iter().map(change).collect()
}

fn take(block: &mut Block) -> Block {
    std::mem::replace(block, Block::new(BlockContent::Divider))
}
