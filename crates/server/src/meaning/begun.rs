//! What is known of a page that could not be read to its end: so that the next try goes on where the last one was, and so that a
//! piece at which a model always fails does not keep the page waiting for ever.
//!
//! It is in memory only. A server that starts anew tries such a piece a few times more.

use std::collections::HashMap;

use zettel_api::PageId;
use zettel_meaning::{PassageVector, Said};

/// So often a model may fail at a piece, each time with a while between two of them: what a proxy or a program that starts says for
/// a minute has passed then.
const TRIES: u32 = 4;
/// When a model has failed at so many pieces of a page in one try, the rest of the page waits for the next one: a program can hang at
/// each of them, for a title that they all have, and every other page would wait meanwhile.
pub(super) const TOO_MANY: usize = 3;
/// After so many tries that ended like that the page is read without whatever there is nothing of.
const TRIES_OF_A_PAGE: u32 = 3;
/// What was computed is kept for so many pages, and that a model has failed for more.
const COMPUTED: usize = 8;
const MOST: usize = 1_000;

#[derive(Debug, Default)]
struct Page {
    computed: HashMap<Said, PassageVector>,
    failed: HashMap<Said, u32>,
    /// How many tries had to be broken off.
    broken_off: u32,
}

#[derive(Debug, Default)]
pub(super) struct Unfinished {
    pages: HashMap<PageId, Page>,
}

/// What is known of a piece.
#[derive(Debug, PartialEq)]
pub(super) enum Begun<'a> {
    Computed(&'a PassageVector),
    /// The page is read without it.
    GivenUp,
}

impl Unfinished {
    pub(super) fn known(&self, page: PageId, said: &Said) -> Option<Begun<'_>> {
        let page = self.pages.get(&page)?;
        if let Some(vector) = page.computed.get(said) {
            return Some(Begun::Computed(vector));
        }
        let failed = page.failed.get(said).copied().unwrap_or_default();
        let is_given_up = failed >= TRIES || page.broken_off >= TRIES_OF_A_PAGE;
        is_given_up.then_some(Begun::GivenUp)
    }

    pub(super) fn computed(&mut self, page: PageId, said: Said, vector: PassageVector) {
        let others = self.pages.iter_mut();
        let others = others.filter(|(other, it)| **other != page && !it.computed.is_empty());
        if others.count() >= COMPUTED {
            self.pages.values_mut().for_each(|it| it.computed.clear());
        }
        self.page(page).computed.insert(said, vector);
    }

    /// Says whether the page is to be tried again for it.
    pub(super) fn failed(&mut self, page: PageId, said: Said) -> bool {
        let times = self.page(page).failed.entry(said).or_default();
        *times += 1;
        let is_given_up = *times >= TRIES;
        if is_given_up {
            tracing::warn!(page = %page.0, "a model has failed at a piece of a page each time, and the page is read without it");
        }
        !is_given_up
    }

    /// The model has failed at [`TOO_MANY`] pieces. Says whether the page is to be tried again.
    pub(super) fn break_off(&mut self, page: PageId) -> bool {
        let known = self.page(page);
        known.broken_off += 1;
        let is_given_up = known.broken_off >= TRIES_OF_A_PAGE;
        if is_given_up {
            tracing::warn!(page = %page.0, "a model has failed at many pieces of a page each time, and the page is read without them");
        }
        !is_given_up
    }

    /// The page is done.
    pub(super) fn forget(&mut self, page: PageId) {
        self.pages.remove(&page);
    }

    fn page(&mut self, page: PageId) -> &mut Page {
        if self.pages.len() >= MOST && !self.pages.contains_key(&page) {
            self.pages.clear();
        }
        self.pages.entry(page).or_default()
    }
}

#[cfg(test)]
mod tests {
    use zettel_meaning::{MadeBy, Size, cut};

    use super::*;

    fn said(text: &str) -> Said {
        cut(text, []).next().unwrap().said()
    }

    #[test]
    fn a_piece_is_given_up_after_a_few_tries_and_the_others_are_kept() {
        let (mut begun, page) = (Unfinished::default(), PageId::generate());
        let made_by = MadeBy::model(Size::BUILT_IN, &["one"]);
        let vector = PassageVector::of(made_by, &[1.0; 384]).unwrap();
        begun.computed(page, said("good"), vector.clone());
        for _ in 1..TRIES {
            assert!(begun.failed(page, said("bad")));
            assert_eq!(begun.known(page, &said("bad")), None);
        }
        assert!(!begun.failed(page, said("bad")));
        assert_eq!(begun.known(page, &said("bad")), Some(Begun::GivenUp));
        assert_eq!(
            begun.known(page, &said("good")),
            Some(Begun::Computed(&vector))
        );
        assert_eq!(begun.known(PageId::generate(), &said("good")), None);

        // One at which the model fails from the beginning to the end is not tried piece by piece.
        let bad = PageId::generate();
        for _ in 1..TRIES_OF_A_PAGE {
            assert!(begun.break_off(bad));
            assert_eq!(begun.known(bad, &said("never tried")), None);
        }
        assert!(!begun.break_off(bad));
        assert_eq!(begun.known(bad, &said("never tried")), Some(Begun::GivenUp));

        // Of many pages the vectors go, and not what was found out about the bad ones.
        for _ in 0..COMPUTED {
            begun.computed(PageId::generate(), said("good"), vector.clone());
        }
        begun.computed(PageId::generate(), said("good"), vector);
        assert_eq!(begun.known(page, &said("good")), None);
        assert_eq!(begun.known(page, &said("bad")), Some(Begun::GivenUp));
        begun.forget(page);
        assert_eq!(begun.known(page, &said("bad")), None);
    }
}
