//! Finds out which block became which.

use std::collections::{HashMap, VecDeque};

use zettel_api::{Block, BlockContent, Inline};

use crate::blocks::{Pair, Traits, best_pairs, between, common_sequence, lines};

/// Where a new block comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Origin {
    /// It is new.
    None,
    /// It is this old block as it was, perhaps in another place.
    Same(usize),
    /// It is this old block, changed.
    Changed(usize),
}

/// The origin of each block of `new`. `plain` are the old blocks as Markdown shows them, and
/// `can_change` says which of them can become something else.
///
/// As many blocks as possible are the same in the same order. Of the others, those that are the same
/// in another place have moved. What is left between two that are the same is paired in order, blocks of
/// one kind with each other and so that most of the text stays. A paragraph that says something else is
/// another one: whoever types in the old one means that.
pub(super) fn origins(
    plain: &[Block],
    new: &[Block],
    can_change: impl Fn(usize) -> bool,
) -> Vec<Origin> {
    let mut names = HashMap::new();
    let mut name = |block: &'_ Block| {
        let next = names.len();
        *names.entry(block.content.clone()).or_insert(next)
    };
    let plain_names: Vec<usize> = plain.iter().map(&mut name).collect();
    let new_names: Vec<usize> = new.iter().map(&mut name).collect();
    let same = common_sequence(&plain_names, &new_names);

    let mut origins = vec![Origin::None; new.len()];
    let mut taken = vec![false; plain.len()];
    for pair in &same {
        origins[pair.want] = Origin::Same(pair.have);
        taken[pair.have] = true;
    }
    let mut moved: HashMap<usize, VecDeque<usize>> = HashMap::new();
    for (index, name) in plain_names.iter().enumerate() {
        if !taken[index] {
            moved.entry(*name).or_default().push_back(index);
        }
    }
    for (index, name) in new_names.iter().enumerate() {
        if origins[index] == Origin::None
            && let Some(old) = moved.get_mut(name).and_then(VecDeque::pop_front)
        {
            origins[index] = Origin::Same(old);
            taken[old] = true;
        }
    }

    for (old, changed) in between(&same, plain.len(), new.len()) {
        let old: Vec<_> = old
            .filter(|index| !taken[*index] && can_change(*index))
            .collect();
        let changed: Vec<_> = changed
            .filter(|index| origins[*index] == Origin::None)
            .collect();
        for pair in pair_alike(plain, &old, new, &changed) {
            origins[pair.want] = Origin::Changed(pair.have);
        }
    }
    origins
}

/// The most combinations that are looked at between two blocks that are the same.
const MAX_COMBINATIONS: usize = 250_000;

/// Pairs of blocks at these places, in order.
fn pair_alike(plain: &[Block], old: &[usize], new: &[Block], changed: &[usize]) -> Vec<Pair> {
    if old.is_empty() || changed.is_empty() {
        return Vec::new();
    }
    if old.len().saturating_mul(changed.len()) > MAX_COMBINATIONS {
        return pair_in_order(plain, old, new, changed);
    }
    let traits = |blocks: &[Block], places: &[usize]| -> Vec<Traits> {
        let traits = |place: &usize| Traits::of(text_of(&blocks[*place].content).into_iter());
        places.iter().map(traits).collect()
    };
    let (old_traits, new_traits) = (traits(plain, old), traits(new, changed));
    let value = |a: usize, b: usize| {
        let (have, want) = (&plain[old[a]].content, &new[changed[b]].content);
        value(have, &old_traits[a], want, &new_traits[b])
    };
    let pairs = best_pairs(old.len(), changed.len(), value).into_iter();
    let pairs = pairs.map(|pair| Pair {
        have: old[pair.have],
        want: changed[pair.want],
    });
    pairs.collect()
}

fn pair_in_order(plain: &[Block], old: &[usize], new: &[Block], changed: &[usize]) -> Vec<Pair> {
    let mut old = old.iter();
    let mut pairs = Vec::new();
    for want in changed {
        // A few steps ahead, so that one block of another kind does not use up all others.
        let found = old
            .clone()
            .take(16)
            .position(|have| is_same_kind(&plain[*have].content, &new[*want].content));
        if let Some(have) = found.and_then(|ahead| old.nth(ahead)) {
            pairs.push(Pair {
                have: *have,
                want: *want,
            });
        }
    }
    pairs
}

fn is_same_kind(a: &BlockContent, b: &BlockContent) -> bool {
    match (a.as_line(), b.as_line()) {
        (Some((a, _)), Some((b, _))) => a == b,
        (None, None) => {
            let is_code = |it: &BlockContent| {
                matches!(it, BlockContent::Code { .. } | BlockContent::Html { .. })
            };
            std::mem::discriminant(a) == std::mem::discriminant(b) || is_code(a) && is_code(b)
        }
        (Some(_), None) | (None, Some(_)) => false,
    }
}

/// How good it is to pair two blocks: mostly how much of the text can stay. `None` if they are not the
/// same block, whatever they say.
fn value(have: &BlockContent, old: &Traits, want: &BlockContent, new: &Traits) -> Option<u32> {
    let is_same_kind = is_same_kind(have, want);
    // A paragraph can become a heading.
    let is_text = have.as_line().is_some() && want.as_line().is_some();
    let has_new_kind = is_text && !old.text().is_empty();
    if !is_same_kind && !(has_new_kind && old.text() == new.text()) {
        return None;
    }
    // Whatever such a block has besides its text stays when that is translated.
    let has_more = matches!(have, BlockContent::Callout { .. });
    if is_text && !has_more && old.is_another(new) {
        return None;
    }
    u32::try_from(1 + 2 * old.alike(new)).ok()
}

/// The text by which a block is told apart from others.
fn text_of(content: &BlockContent) -> Vec<char> {
    match content {
        BlockContent::Code { text, .. }
        | BlockContent::Html { text, .. }
        | BlockContent::Unsupported { text, .. }
        | BlockContent::Image { alt: text, .. }
        | BlockContent::File { name: text, .. } => text.chars().collect(),
        BlockContent::Paragraph { .. }
        | BlockContent::Heading { .. }
        | BlockContent::Bulleted { .. }
        | BlockContent::Numbered { .. }
        | BlockContent::Todo { .. }
        | BlockContent::Toggle { .. }
        | BlockContent::Quote { .. }
        | BlockContent::LinkPreview { .. }
        | BlockContent::Embed { .. }
        | BlockContent::Callout { .. }
        | BlockContent::Divider
        | BlockContent::Contents
        | BlockContent::PageLink { .. }
        | BlockContent::Database { .. }
        | BlockContent::Table { .. } => {
            let inlines = lines(content).into_iter().flatten();
            let texts = inlines.map(|inline| match inline {
                Inline::Text { text, .. } => text.as_str(),
                Inline::LineBreak => "\n",
                Inline::Mention { .. } | Inline::PageLink { .. } => "\u{fffc}",
            });
            texts.flat_map(str::chars).collect()
        }
    }
}
