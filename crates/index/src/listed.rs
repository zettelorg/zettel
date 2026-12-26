//! Words by access list.
//!
//! **Security rule: whoever looks through words, for a beginning or for something similar, looks only at
//! those of their own lists.** Otherwise the time would tell of the others: ten hidden pages with a million
//! words that begin with "mar" made a search for "mar" take a thousand times as long, and give up.
//!
//! So each word of a page is also indexed with the page's list in front. A whole word is looked up in what
//! all lists share: a hidden page that has it costs one entry of a few nanoseconds, however long it is.

use sha2::{Digest as _, Sha256};
use tantivy_fst::Automaton;
use zettel_api::AccessListId;

/// How many letters a list has in front of a word.
const LENGTH: usize = 8;
/// Six bits each.
const LETTERS: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ_abcdefghijklmnopqrstuvwxyz~";

/// A list in front of a word: 48 bits of a hash of its id, because each word is stored once for each list,
/// and an id is long. If two lists had the same, searches of one would also go through the words of the
/// other, and still find only pages that may be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct ListCode([u8; LENGTH]);

impl ListCode {
    pub(crate) fn new(list: AccessListId) -> Self {
        let hash: [u8; 32] = Sha256::digest(list.0.as_bytes()).into();
        let [a, b, c, d, e, f, ..] = hash;
        let bits = u64::from_be_bytes([0, 0, a, b, c, d, e, f]);
        Self(std::array::from_fn(|at| {
            let shift = 6 * (LENGTH - 1 - at);
            let letter = usize::try_from((bits >> shift) & 63).unwrap_or_default();
            LETTERS.get(letter).copied().unwrap_or(b'0')
        }))
    }

    pub(crate) fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).unwrap_or_default()
    }
}

/// Takes a token of the vocabulary apart.
pub(crate) fn split(token: &[u8]) -> Option<(ListCode, &str)> {
    let (list, word) = token.split_first_chunk()?;
    Some((ListCode(*list), std::str::from_utf8(word).ok()?))
}

/// Accepts the words that `word` accepts, in some lists and in no others.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Among<'l, A> {
    /// In order.
    pub(crate) lists: &'l [ListCode],
    pub(crate) word: A,
}

#[derive(Debug, Clone)]
pub(crate) enum State<S> {
    /// So many letters of a list were read, and these lists begin like that.
    List {
        from: usize,
        to: usize,
        letters: usize,
    },
    Word(S),
    Dead,
}

impl<A: Automaton> Automaton for Among<'_, A> {
    type State = State<A::State>;

    fn start(&self) -> Self::State {
        State::List {
            from: 0,
            to: self.lists.len(),
            letters: 0,
        }
    }

    fn is_match(&self, state: &Self::State) -> bool {
        match state {
            State::Word(state) => self.word.is_match(state),
            State::List { .. } | State::Dead => false,
        }
    }

    fn can_match(&self, state: &Self::State) -> bool {
        match state {
            State::Word(state) => self.word.can_match(state),
            State::List { .. } => true,
            State::Dead => false,
        }
    }

    fn accept(&self, state: &Self::State, letter: u8) -> Self::State {
        match state {
            State::Word(state) => State::Word(self.word.accept(state, letter)),
            State::List { from, to, letters } => {
                let lists = self.lists.get(*from..*to).unwrap_or_default();
                let next = |list: &ListCode| list.0.get(*letters).copied().unwrap_or_default();
                let start = lists.partition_point(|list| next(list) < letter);
                let end = lists.partition_point(|list| next(list) <= letter);
                if start == end {
                    State::Dead
                } else if letters + 1 == LENGTH {
                    State::Word(self.word.start())
                } else {
                    State::List {
                        from: from + start,
                        to: from + end,
                        letters: letters + 1,
                    }
                }
            }
            State::Dead => State::Dead,
        }
    }
}

/// Accepts the words that `word` accepts and that begin with a text.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BeginningLike<'t, A> {
    pub(crate) start: Beginning<'t>,
    pub(crate) word: A,
}

impl<A: Automaton> Automaton for BeginningLike<'_, A> {
    type State = (Option<usize>, A::State);

    fn start(&self) -> Self::State {
        (self.start.start(), self.word.start())
    }

    fn is_match(&self, (start, word): &Self::State) -> bool {
        self.start.is_match(start) && self.word.is_match(word)
    }

    fn can_match(&self, (start, word): &Self::State) -> bool {
        self.start.can_match(start) && self.word.can_match(word)
    }

    fn accept(&self, (start, word): &Self::State, letter: u8) -> Self::State {
        let start = self.start.accept(start, letter);
        (start, self.word.accept(word, letter))
    }
}

/// Accepts everything that begins with a text.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Beginning<'t>(pub(crate) &'t str);

impl Automaton for Beginning<'_> {
    /// The number of bytes that were right, or nothing after a wrong one.
    type State = Option<usize>;

    fn start(&self) -> Self::State {
        Some(0)
    }

    fn is_match(&self, state: &Self::State) -> bool {
        *state == Some(self.0.len())
    }

    fn can_match(&self, state: &Self::State) -> bool {
        state.is_some()
    }

    fn will_always_match(&self, state: &Self::State) -> bool {
        self.is_match(state)
    }

    fn accept(&self, state: &Self::State, letter: u8) -> Self::State {
        let right = (*state)?;
        match self.0.as_bytes().get(right) {
            None => Some(right),
            Some(wanted) => (*wanted == letter).then_some(right + 1),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use proptest::prelude::*;
    use uuid::Uuid;

    use super::*;

    fn code(number: u128) -> ListCode {
        ListCode::new(AccessListId(Uuid::from_u128(number)))
    }

    #[test]
    fn a_list_has_a_code_of_its_own_that_can_be_read_again() {
        // Whatever part of the ids is different.
        for shift in (0..128).step_by(8) {
            assert_ne!(code(1 << shift), code(0));
        }
        assert!(LETTERS.is_sorted());
        let token = format!("{}東京", code(7).as_str());
        assert_eq!(split(token.as_bytes()), Some((code(7), "東京")));
        assert_eq!(split(b"short"), None);
    }

    proptest! {
        #[test]
        fn only_words_of_these_lists_are_accepted(
            lists in prop::collection::btree_set(0_u128..300, 0..12),
            other in 0_u128..300,
            start in "[ab]{0,3}",
            word in "[ab]{0,5}",
        ) {
            let codes: Vec<ListCode> = lists.iter().map(|list| code(*list)).collect::<BTreeSet<_>>().into_iter().collect();
            let among = Among { lists: &codes, word: Beginning(&start) };
            let token = format!("{}{word}", code(other).as_str());
            let mut state = among.start();
            for letter in token.bytes() {
                state = among.accept(&state, letter);
            }
            let is_wanted = lists.contains(&other) && word.starts_with(&start);
            prop_assert_eq!(among.is_match(&state), is_wanted);
            prop_assert!(among.can_match(&state) || !is_wanted);
        }
    }
}
