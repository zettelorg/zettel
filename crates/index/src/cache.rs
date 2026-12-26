//! Parts of files that were read lately. There is one for all indexes of the program, so that its size does
//! not depend on how many are open.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

/// How much is kept in all, in bytes.
const MOST: usize = 64_000_000;
/// It is kept in so many places, so that many threads can look at once.
const PLACES: usize = 16;
/// Larger pieces are not kept: one of them would drive out thousands of others.
pub(crate) const LARGEST: usize = MOST / PLACES / 4;

/// Where a piece begins: the number of an open file, and its first part. And how many parts it has.
pub(crate) type Key = (u64, usize, usize);

#[derive(Debug, Default)]
struct Place {
    pieces: HashMap<Key, (Arc<[u8]>, Used)>,
    /// The first of these goes first, unless it was used since it was put there.
    queue: VecDeque<Key>,
    size: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Used {
    Again,
    Not,
}

#[derive(Debug)]
pub(crate) struct Cache {
    places: [Mutex<Place>; PLACES],
    most: usize,
}

pub(crate) static CACHE: LazyLock<Cache> = LazyLock::new(|| Cache::new(MOST));

impl Cache {
    fn new(most: usize) -> Self {
        Self {
            places: std::array::from_fn(|_| Mutex::default()),
            most: most / PLACES,
        }
    }

    fn place(&self, (file, first, _): Key) -> &Mutex<Place> {
        let file = usize::try_from(file).unwrap_or_default();
        let [place, ..] = &self.places;
        self.places.get((file + first) % PLACES).unwrap_or(place)
    }

    #[cfg(test)]
    pub(crate) fn clear(&self) {
        for place in &self.places {
            *place.lock().unwrap() = Place::default();
        }
    }

    pub(crate) fn get(&self, key: Key) -> Option<Arc<[u8]>> {
        let mut place = self
            .place(key)
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (piece, used) = place.pieces.get_mut(&key)?;
        *used = Used::Again;
        Some(Arc::clone(piece))
    }

    pub(crate) fn put(&self, key: Key, piece: &Arc<[u8]>) {
        let mut place = self
            .place(key)
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if place.pieces.contains_key(&key) {
            return;
        }
        place.pieces.insert(key, (Arc::clone(piece), Used::Not));
        place.queue.push_back(key);
        place.size += piece.len();
        while place.size > self.most
            && let Some(key) = place.queue.pop_front()
        {
            place.drop_or_keep(key);
        }
    }
}

impl Place {
    fn drop_or_keep(&mut self, key: Key) {
        match self.pieces.get_mut(&key) {
            Some((_, used)) if *used == Used::Again => {
                *used = Used::Not;
                self.queue.push_back(key);
            }
            Some(_) | None => {
                let piece = self.pieces.remove(&key);
                self.size -= piece.map_or(0, |(piece, _)| piece.len());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_never_holds_more_than_it_may_and_keeps_what_is_used() {
        let cache = Cache::new(PLACES * 1_000);
        let piece: Arc<[u8]> = vec![0; 100].into();
        let favourite = (0, 0, 1);
        cache.put(favourite, &piece);
        for number in 1..5_000 {
            cache.put((0, number, 1), &piece);
            assert!(cache.get(favourite).is_some(), "{number}");
        }
        let held = |place: &Mutex<Place>| {
            let place = place.lock().unwrap();
            assert_eq!(place.pieces.len(), place.queue.len());
            assert_eq!(place.pieces.len() * 100, place.size);
            place.size
        };
        assert!(cache.places.iter().all(|place| held(place) <= 1_000));
        assert!(cache.get((0, 1, 1)).is_none());
        assert!(cache.get((0, 4_999, 1)).is_some());
    }
}
