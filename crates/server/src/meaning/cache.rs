//! The numbers of pages that somebody has searched among, in memory.
//!
//! It is a copy of what the database has, and has room for so many bytes. If there is no more, whatever nobody has asked for
//! for the longest time goes. So it says nothing about who may read a page, and a search must not depend on what is in here,
//! but for the time that it takes: whoever asks gets the rest from the database.
//!
//! Texts and comments have a cache each: whoever is not told what people say has nothing to do with the second, and is not even
//! slower for it.
//!
//! **What is deleted or moved leaves at once**, when the commit is announced. Somebody can be reading the same page from the
//! database at that moment, so a page is only kept if nothing has changed about it since they began.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use zettel_api::{PageId, WorkspaceId};
use zettel_meaning::{Passage, Passages};

/// What a page takes besides its passages.
const PAGE: usize = 256;
/// How many changes are known by the page. Whoever began before all of these keeps nothing.
const CHANGES: usize = 4_096;

type Key = (WorkspaceId, PageId);

/// A moment in the order of all changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Moment(u64);

#[derive(Debug)]
pub(super) struct Cache<K> {
    most: usize,
    kept: Mutex<Kept<K>>,
}

#[derive(Debug)]
struct Kept<K> {
    pages: HashMap<Key, Held<K>>,
    bytes: usize,
    /// Goes up with each question.
    asked: u64,
    changes: VecDeque<Key>,
    /// The number of the change after the last of `changes`.
    changed: u64,
}

#[derive(Debug)]
struct Held<K> {
    passages: Arc<Passages<K>>,
    asked: u64,
}

impl<K> Default for Kept<K> {
    fn default() -> Self {
        Self {
            pages: HashMap::new(),
            bytes: 0,
            asked: 0,
            changes: VecDeque::new(),
            changed: 0,
        }
    }
}

fn weight<K>(passages: &Passages<K>) -> usize {
    PAGE + passages.0.len() * size_of::<Passage<K>>()
}

impl<K> Kept<K> {
    fn put(&mut self, key: Key, passages: Arc<Passages<K>>) {
        self.take(key);
        self.bytes += weight(&passages);
        let asked = self.asked;
        self.pages.insert(key, Held { passages, asked });
    }

    fn take(&mut self, key: Key) -> bool {
        let held = self.pages.remove(&key);
        if let Some(held) = &held {
            self.bytes -= weight(&held.passages);
        }
        held.is_some()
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
        let mut asked: Vec<(u64, Key)> = self
            .pages
            .iter()
            .map(|(key, held)| (held.asked, *key))
            .collect();
        asked.sort_unstable_by_key(|(asked, (workspace, page))| (*asked, workspace.0, page.0));
        for (_, key) in asked {
            if self.bytes <= most - most / 8 {
                break;
            }
            self.take(key);
        }
    }
}

impl<K> Cache<K> {
    pub(super) fn new(most: usize) -> Self {
        Self {
            most,
            kept: Mutex::default(),
        }
    }

    /// Nothing that holds the lock can leave it half changed, so a panic does not spoil it.
    fn kept(&self) -> MutexGuard<'_, Kept<K>> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How many passages there is room for, about.
    pub(super) fn room(&self) -> usize {
        self.most / size_of::<Passage<K>>()
    }

    /// Those of these pages that are here, in this order.
    pub(super) fn get(
        &self,
        workspace: WorkspaceId,
        pages: &[PageId],
    ) -> Vec<Option<Arc<Passages<K>>>> {
        let mut kept = self.kept();
        kept.asked += 1;
        let asked = kept.asked;
        let held = pages.iter().map(|page| {
            let held = kept.pages.get_mut(&(workspace, *page))?;
            held.asked = asked;
            Some(Arc::clone(&held.passages))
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
        workspace: WorkspaceId,
        read: &HashMap<PageId, Arc<Passages<K>>>,
        since: Moment,
    ) {
        let mut kept = self.kept();
        let Some(changed) = kept.since(since) else {
            return;
        };
        let changed: Vec<Key> = changed.copied().collect();
        for (page, passages) in read {
            let key = (workspace, *page);
            if !changed.contains(&key) {
                kept.put(key, Arc::clone(passages));
            }
        }
        kept.make_room(self.most);
    }

    /// The page has other numbers now. They are kept if somebody has asked for this page before.
    pub(super) fn renew(&self, workspace: WorkspaceId, page: PageId, passages: Passages<K>) {
        let key = (workspace, page);
        let mut kept = self.kept();
        kept.note_change(key);
        if kept.pages.contains_key(&key) {
            kept.put(key, Arc::new(passages));
            kept.make_room(self.most);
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
    use zettel_meaning::{OfText, PassageVector, cut};

    use super::*;

    const A: WorkspaceId = WorkspaceId(Uuid::from_u128(1));
    const B: WorkspaceId = WorkspaceId(Uuid::from_u128(2));

    fn page(number: u128) -> PageId {
        PageId(Uuid::from_u128(number))
    }

    fn passages(count: usize) -> Passages<OfText> {
        let passage = Passage {
            hash: cut("A page", []).next().unwrap().hash(),
            vector: PassageVector::of(&[1.0; 384]).unwrap(),
        };
        Passages(vec![passage; count])
    }

    fn read(pages: impl IntoIterator<Item = u128>) -> HashMap<PageId, Arc<Passages<OfText>>> {
        let pages = pages.into_iter();
        pages
            .map(|number| (page(number), Arc::new(passages(1))))
            .collect()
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
        cache.keep(A, &read(1..5), since);
        assert_eq!(here(&cache, A, 0..9), [3, 4]);
        cache.keep(A, &read(1..5), cache.now());
        assert_eq!(here(&cache, A, 0..9), [1, 2, 3, 4]);
        cache.renew(A, page(2), passages(3));
        let found = cache.get(A, &[page(2), page(9)]);
        assert_eq!(found[0].as_ref().map(|it| it.0.len()), Some(3));
        assert!(found[1].is_none());

        // Deleted: it is gone at once, and the bytes with it.
        cache.remove(A, &[page(2)]);
        assert_eq!(here(&cache, A, 0..9), [1, 3, 4]);
        let since = cache.now();
        cache.forget(A);
        assert_eq!((here(&cache, A, 0..9), cache.kept().bytes), (vec![], 0));
        cache.keep(A, &read(1..5), since);
        assert_eq!(here(&cache, A, 0..9), [], "nobody knows what has changed");
    }

    #[test]
    fn whoever_began_very_long_ago_keeps_nothing() {
        let cache = Cache::new(1 << 20);
        let since = cache.now();
        for _ in 0..=CHANGES {
            cache.remove(B, &[page(1)]);
        }
        cache.keep(A, &read(1..5), since);
        assert_eq!(here(&cache, A, 0..9), []);
    }

    #[test]
    fn what_nobody_asks_for_makes_room() {
        let one = weight(&passages(1));
        let cache = Cache::new(one * 8);
        cache.keep(A, &read(0..8), cache.now());
        assert_eq!(here(&cache, A, 0..20).len(), 8);
        cache.get(A, &(0..4).map(page).collect::<Vec<_>>());
        cache.keep(A, &read(10..11), cache.now());
        let left = here(&cache, A, 0..20);
        assert!(
            left.starts_with(&[0, 1, 2, 3]) && left.len() == 7,
            "{left:?}"
        );
        assert!(cache.kept().bytes <= one * 8);
    }
}
