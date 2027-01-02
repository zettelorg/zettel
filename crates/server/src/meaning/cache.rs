//! The numbers of pages that somebody has searched among, in memory.
//!
//! It is a copy of what the database has, and has room for so many bytes. If there is no more, whatever was asked for by the
//! oldest search goes. So it says nothing about who may read a page, and a search must not depend on what is in here,
//! but for the time that it takes: whoever asks gets the rest from the database.
//!
//! A search goes through all pages that somebody can read, the last edited first, and the next one goes the same way. So of
//! what one search has asked for the end goes first, and no search compares more than there is room for ([`Cache::room`]):
//! the second one finds everything here. That nothing is known of a page is kept as well. Otherwise the database would be
//! asked about it each time, and for a page that the disk has lost it takes many tries to say so.
//!
//! Texts and comments have a cache each: whoever is not told what people say has nothing to do with the second, and is not even
//! slower for it.
//!
//! **What is deleted or moved leaves at once**, when the commit is announced. Somebody can be reading the same page from the
//! database at that moment, so a page is only kept if nothing has changed about it since they began.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use zettel_api::{PageId, WorkspaceId};
use zettel_index::Kept;
use zettel_meaning::{MadeBy, Passages};

/// How many changes are known by the page. Whoever began before all of these keeps nothing.
const CHANGES: usize = 4_096;

type Key = (WorkspaceId, PageId);

/// A page's place among all that searches have asked for: which search it was, and how many pages it had asked for before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Place {
    pub(super) search: u64,
    pub(super) at: usize,
}

impl Place {
    pub(super) fn after(self, pages: usize) -> Self {
        Self {
            at: self.at + pages,
            ..self
        }
    }
}

/// A moment in the order of all changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Moment(u64);

#[derive(Debug)]
pub(super) struct Cache<K> {
    most: AtomicUsize,
    kept: Mutex<Pages<K>>,
}

#[derive(Debug)]
struct Pages<K> {
    pages: HashMap<Key, Held<K>>,
    bytes: usize,
    changes: VecDeque<Key>,
    /// The number of the change after the last of `changes`.
    changed: u64,
}

#[derive(Debug)]
struct Held<K> {
    /// The model of which this says something. To whoever asks for what another one has made it says nothing.
    made_by: MadeBy,
    /// `None` if no model has read the page, or nobody can say what it has made of it.
    passages: Kept<K>,
    place: Place,
}

impl<K> Default for Pages<K> {
    fn default() -> Self {
        Self {
            pages: HashMap::new(),
            bytes: 0,
            changes: VecDeque::new(),
            changed: 0,
        }
    }
}

fn weight<K>(passages: Option<&Passages<K>>) -> usize {
    passages.map_or(Passages::<K>::NONE, Passages::memory)
}

impl<K> Pages<K> {
    fn put(&mut self, key: Key, held: Held<K>) {
        self.take(key);
        self.bytes += weight(held.passages.as_deref());
        self.pages.insert(key, held);
    }

    fn take(&mut self, key: Key) {
        if let Some(held) = self.pages.remove(&key) {
            self.bytes -= weight(held.passages.as_deref());
        }
    }

    fn note_change(&mut self, key: Key) {
        if self.changes.len() == CHANGES {
            self.changes.pop_front();
        }
        self.changes.push_back(key);
        self.changed += 1;
    }

    /// Nobody knows any more what has changed.
    fn forget_changes(&mut self) {
        self.changes.clear();
        self.changed += 1;
    }

    /// What has changed since then. `None` if that is not known any more.
    fn since(&self, then: Moment) -> Option<impl Iterator<Item = &Key>> {
        let count = usize::try_from(self.changed - then.0).ok()?;
        let first = self.changes.len().checked_sub(count)?;
        Some(self.changes.range(first..))
    }

    /// Makes room, for a little more than what is missing: so that is not done for every page.
    fn make_room(&mut self, most: usize) {
        if self.bytes <= most {
            return;
        }
        let mut pages: Vec<(u64, Reverse<usize>, Key)> = self
            .pages
            .iter()
            .map(|(key, held)| (held.place.search, Reverse(held.place.at), *key))
            .collect();
        pages.sort_unstable_by_key(|(search, at, (workspace, page))| {
            (*search, *at, workspace.0, page.0)
        });
        for (.., key) in pages {
            if self.bytes <= room(most) {
                break;
            }
            self.take(key);
        }
    }
}

/// What is left of a full cache once there is room again.
pub(super) fn room(most: usize) -> usize {
    most - most / 8
}

impl<K> Cache<K> {
    pub(super) fn new(most: usize) -> Self {
        Self {
            most: most.into(),
            kept: Mutex::default(),
        }
    }

    /// Nothing that holds the lock can leave it half changed, so a panic does not spoil it.
    fn kept(&self) -> MutexGuard<'_, Pages<K>> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How much of what one search asks for stays here until the next one, in bytes as [`Passages::memory`] counts them.
    pub(super) fn room(&self) -> usize {
        room(self.most.load(Ordering::Relaxed))
    }

    /// There is so much room from now on.
    pub(super) fn resize(&self, most: usize) {
        self.most.store(most, Ordering::Relaxed);
        self.kept().make_room(most);
    }

    /// What is known of these pages here, in this order. The first of them has this place. `None`: ask the database.
    pub(super) fn get(
        &self,
        (workspace, made_by): (WorkspaceId, MadeBy),
        pages: &[PageId],
        first: Place,
    ) -> Vec<Option<Kept<K>>> {
        let mut kept = self.kept();
        let held = pages.iter().enumerate().map(|(n, page)| {
            let held = kept.pages.get_mut(&(workspace, *page));
            let held = held.filter(|held| held.made_by == made_by)?;
            held.place = first.after(n);
            Some(held.passages.clone())
        });
        held.collect()
    }

    /// Now. Ask before the database is read.
    pub(super) fn now(&self) -> Moment {
        Moment(self.kept().changed)
    }

    /// Keeps what was read from the database after `since`, but for pages that have changed meanwhile.
    pub(super) fn keep(
        &self,
        (workspace, made_by): (WorkspaceId, MadeBy),
        read: Vec<(PageId, Place, Kept<K>)>,
        since: Moment,
    ) {
        let mut kept = self.kept();
        let Some(changed) = kept.since(since) else {
            return;
        };
        let changed: HashSet<Key> = changed.copied().collect();
        for (page, place, passages) in read {
            let key = (workspace, page);
            if !changed.contains(&key) {
                let held = Held {
                    made_by,
                    passages,
                    place,
                };
                kept.put(key, held);
            }
        }
        kept.make_room(self.most.load(Ordering::Relaxed));
    }

    /// The page has other numbers now. They are kept if somebody has asked before for what this model makes of the page.
    pub(super) fn renew(&self, workspace: WorkspaceId, page: PageId, passages: Passages<K>) {
        let key = (workspace, page);
        let mut kept = self.kept();
        kept.note_change(key);
        let made_by = passages.made_by();
        let held = kept.pages.get(&key).filter(|it| it.made_by == made_by);
        if let Some(place) = held.map(|held| held.place) {
            let held = Held {
                made_by,
                passages: Some(Arc::new(passages)),
                place,
            };
            kept.put(key, held);
            kept.make_room(self.most.load(Ordering::Relaxed));
        }
    }

    /// These pages were changed, so something can be known of one of which nothing was: such as of one that is back from the trash.
    pub(super) fn ask_again(&self, workspace: WorkspaceId, pages: &[PageId]) {
        let mut kept = self.kept();
        for page in pages {
            let key = (workspace, *page);
            if kept
                .pages
                .get(&key)
                .is_some_and(|held| held.passages.is_none())
            {
                kept.take(key);
            }
            kept.note_change(key);
        }
    }

    /// These pages were deleted or moved.
    pub(super) fn remove(&self, workspace: WorkspaceId, pages: &[PageId]) {
        let mut kept = self.kept();
        for page in pages {
            kept.take((workspace, *page));
            kept.note_change((workspace, *page));
        }
    }

    pub(super) fn forget(&self, workspace: WorkspaceId) {
        let mut kept = self.kept();
        kept.forget_changes();
        let of_it: Vec<Key> = kept.pages.keys().copied().collect();
        for key in of_it.into_iter().filter(|(other, _)| *other == workspace) {
            kept.take(key);
        }
    }

    /// Nobody knows what was deleted.
    pub(super) fn clear(&self) {
        let mut kept = self.kept();
        kept.forget_changes();
        (kept.pages, kept.bytes) = (HashMap::new(), 0);
    }

    #[cfg(test)]
    pub(super) fn has(&self, workspace: WorkspaceId, page: PageId) -> bool {
        self.kept().pages.contains_key(&(workspace, page))
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;
    use zettel_meaning::{OfText, PassageVector, Size, cut};

    use super::*;

    const A: WorkspaceId = WorkspaceId(Uuid::from_u128(1));
    const B: WorkspaceId = WorkspaceId(Uuid::from_u128(2));

    fn page(number: u128) -> PageId {
        PageId(Uuid::from_u128(number))
    }

    fn model(name: &str) -> MadeBy {
        MadeBy::model(Size::BUILT_IN, &[name])
    }

    fn made(by: &str, count: usize) -> Passages<OfText> {
        let hash = cut("A page", []).next().unwrap().hash();
        let vector = PassageVector::of(model(by), &[1.0; 384]).unwrap();
        let mut passages = Passages::none(model(by));
        for _ in 0..count {
            passages.push(hash, &vector).unwrap();
        }
        passages
    }

    fn passages(count: usize) -> Passages<OfText> {
        made("one", count)
    }

    /// What the search with this number gets of these pages from the database.
    fn read(search: u64, pages: std::ops::Range<usize>) -> Vec<(PageId, Place, Kept<OfText>)> {
        let read = pages.map(|at| {
            let number = u128::try_from(at).unwrap();
            let passages = Some(Arc::new(passages(1)));
            (page(number), Place { search, at }, passages)
        });
        read.collect()
    }

    fn here(
        cache: &Cache<OfText>,
        workspace: WorkspaceId,
        pages: std::ops::Range<u128>,
    ) -> Vec<u128> {
        pages.filter(|it| cache.has(workspace, page(*it))).collect()
    }

    #[test]
    fn what_changes_while_somebody_reads_it_is_not_kept_as_it_was() {
        let cache = Cache::new(1 << 20);
        let since = cache.now();
        cache.remove(A, &[page(1)]);
        cache.renew(A, page(2), passages(3));
        // The same page in another workspace is another page.
        cache.remove(B, &[page(3)]);
        cache.keep((A, model("one")), read(1, 1..5), since);
        assert_eq!(here(&cache, A, 0..9), [3, 4]);
        cache.keep((A, model("one")), read(1, 1..5), cache.now());
        assert_eq!(here(&cache, A, 0..9), [1, 2, 3, 4]);
        cache.renew(A, page(2), passages(3));
        let found = cache.get(
            (A, model("one")),
            &[page(2), page(9)],
            Place { search: 2, at: 0 },
        );
        let known = found[0].as_ref().unwrap().as_ref().unwrap();
        assert_eq!(known.len(), 3);
        assert!(found[1].is_none());

        // Deleted: it is gone at once, and the bytes with it.
        cache.remove(A, &[page(2)]);
        assert_eq!(here(&cache, A, 0..9), [1, 3, 4]);
        let since = cache.now();
        cache.forget(A);
        assert_eq!((here(&cache, A, 0..9), cache.kept().bytes), (vec![], 0));
        cache.keep((A, model("one")), read(1, 1..5), since);
        assert_eq!(here(&cache, A, 0..9), [], "nobody knows what has changed");
    }

    #[test]
    fn whoever_began_very_long_ago_keeps_nothing() {
        let cache = Cache::new(1 << 20);
        let since = cache.now();
        for _ in 0..=CHANGES {
            cache.remove(B, &[page(1)]);
        }
        cache.keep((A, model("one")), read(1, 1..5), since);
        assert_eq!(here(&cache, A, 0..9), []);
    }

    #[test]
    fn what_an_older_search_has_asked_for_makes_room() {
        let one = passages(1).memory();
        let cache = Cache::new(one * 8);
        cache.keep((A, model("one")), read(1, 0..8), cache.now());
        assert_eq!(here(&cache, A, 0..20).len(), 8);
        let first: Vec<_> = (0..4).map(page).collect();
        cache.get((A, model("one")), &first, Place { search: 2, at: 0 });
        cache.keep((A, model("one")), read(2, 10..11), cache.now());
        // Of the first search the pages that it asked for last.
        assert_eq!(here(&cache, A, 0..20), [0, 1, 2, 3, 4, 5, 10]);
        assert!(cache.kept().bytes <= one * 8);
    }

    /// Whoever comes back finds all that a search may compare, however much more there is and whoever searches elsewhere.
    #[test]
    fn the_second_search_finds_everything() {
        let one = passages(1).memory();
        let cache = Cache::new(one * 80);
        cache.keep((B, model("one")), read(1, 0..70), cache.now());
        for begin in (0..90).step_by(10) {
            cache.keep((A, model("one")), read(2, begin..begin + 10), cache.now());
        }
        let fits = u128::try_from(cache.room() / one).unwrap();
        assert_eq!(fits, 70);
        let kept = here(&cache, A, 0..100);
        assert!(kept.starts_with(&(0..fits).collect::<Vec<_>>()), "{kept:?}");
    }

    #[test]
    fn that_nothing_is_known_is_known() {
        let cache = Cache::<OfText>::new(1 << 20);
        let place = Place { search: 1, at: 0 };
        cache.keep((A, model("one")), vec![(page(1), place, None)], cache.now());
        assert!(matches!(
            cache.get((A, model("one")), &[page(1), page(2)], place)[..],
            [Some(None), None]
        ));
        assert_eq!(cache.kept().bytes, Passages::<OfText>::NONE);
        cache.keep((A, model("one")), read(1, 2..3), cache.now());
        cache.ask_again(A, &[page(1), page(2)]);
        assert_eq!(
            here(&cache, A, 0..9),
            [2],
            "what is known stays until it is renewed"
        );
        cache.keep((A, model("one")), vec![(page(1), place, None)], cache.now());
        cache.renew(A, page(1), passages(2));
        assert!(matches!(
            cache.get((A, model("one")), &[page(1)], place)[..],
            [Some(Some(_))]
        ));
    }

    /// Two models are there while one is exchanged for the other.
    #[test]
    fn what_one_model_has_made_says_nothing_to_another_one() {
        let cache = Cache::new(1 << 20);
        let place = Place { search: 1, at: 0 };
        let asks = |by: &str| cache.get((A, model(by)), &[page(1)], place)[0].clone();
        // The new one has not read the page yet: that is known of the new one, and not of the other.
        cache.keep((A, model("new")), vec![(page(1), place, None)], cache.now());
        assert!(asks("new").is_some_and(|known| known.is_none()));
        assert!(asks("old").is_none());
        let old = Some(Arc::new(made("old", 2)));
        cache.keep((A, model("old")), vec![(page(1), place, old)], cache.now());
        assert!(asks("old").is_some() && asks("new").is_none());

        // What the new one reads meanwhile is for nobody yet.
        cache.renew(A, page(1), made("new", 3));
        assert_eq!(asks("old").unwrap().unwrap().len(), 2);
        cache.renew(A, page(1), made("old", 4));
        assert_eq!(asks("old").unwrap().unwrap().len(), 4);
        cache.resize(0);
        assert!(asks("old").is_none());
    }
}
