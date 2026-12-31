//! Which page is in which, and what the titles above a page have of a query: "Budget" below "Kitchen" answers "kitchen
//! budget".
//!
//! A page is stored with the id of the one that it is in, and nothing else about its place. So moving a page changes one
//! page of the index, however many are below it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use tantivy::{DocId, Searcher};
use zettel_find::TermSet;

use crate::columns::{Columns, Key};
use crate::segment::Segment;

/// The page that each page is in, over all segments. Whatever is stored has a place: of a segment those after another, and
/// the segments in their order. A page that is stored twice (`Edition`) is known by one of its places. It has all pages,
/// whoever may read them, and says nothing by itself: [`Heard`] asks about each page on the way up whether it may be read.
#[derive(Debug, Default)]
pub(crate) struct Tree {
    /// Where each segment begins.
    starts: Vec<usize>,
    /// The place by which the page at each place is known.
    known_by: Vec<u32>,
    /// By that place.
    above: Vec<Option<u32>>,
}

/// The tree of the segments that were searched last.
#[derive(Debug, Default)]
pub(crate) struct LatestTree(Mutex<Option<(u64, Arc<Tree>)>>);

impl LatestTree {
    pub(crate) fn of(&self, searcher: &Searcher) -> tantivy::Result<Arc<Tree>> {
        let now = searcher.generation().generation_id();
        let mut latest = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((generation, tree)) = latest.as_ref()
            && *generation == now
        {
            return Ok(Arc::clone(tree));
        }
        let tree = Arc::new(Tree::read(searcher)?);
        *latest = Some((now, Arc::clone(&tree)));
        Ok(tree)
    }
}

impl Tree {
    fn read(searcher: &Searcher) -> tantivy::Result<Self> {
        let mut starts = vec![0];
        let mut places: HashMap<Key, u32> = HashMap::new();
        let mut known_by: Vec<u32> = Vec::new();
        let mut parents: Vec<Option<Key>> = Vec::new();
        for reader in searcher.segment_readers() {
            let columns = Columns::open(reader)?;
            for doc in 0..reader.max_doc() {
                let place = u32::try_from(parents.len()).unwrap_or(u32::MAX);
                // A page that was written again is still there as it was, marked as deleted.
                let is_alive = reader
                    .alive_bitset()
                    .is_none_or(|alive| alive.is_alive(doc));
                let known = is_alive.then(|| *places.entry(columns.key(doc)).or_insert(place));
                known_by.push(known.unwrap_or(place));
                parents.push(columns.parent(doc).filter(|_| is_alive));
            }
            starts.push(parents.len());
        }
        let place = |parent: Option<Key>| places.get(&parent?).copied();
        let above = parents.into_iter().map(place).collect();
        Ok(Self {
            starts,
            known_by,
            above,
        })
    }

    /// The place by which a page is known.
    fn place(&self, segment: &Segment, doc: DocId) -> Option<usize> {
        let start = self.starts.get(segment.reader_number)?;
        let known = self.known_by.get(start + usize::try_from(doc).ok()?)?;
        usize::try_from(*known).ok()
    }

    fn above(&self, place: usize) -> Option<usize> {
        usize::try_from((*self.above.get(place)?)?).ok()
    }
}

/// What the titles that somebody can read have of a query, and by that those of the pages below them.
///
/// **Security rule: the way up ends at the first page that this person cannot read**, and so nobody learns what is
/// written above it. The browser, which knows only the pages of its reader, ends there too.
#[derive(Debug)]
pub(crate) struct Heard<'s> {
    tree: &'s Tree,
    /// Whether this person can read the page at each place.
    readable: Vec<bool>,
    /// The terms that the title of each page surely has.
    titles: Vec<TermSet>,
    /// The terms of all titles above each page, as far as somebody has asked.
    known: Vec<Option<TermSet>>,
}

impl<'s> Heard<'s> {
    pub(crate) fn new(tree: &'s Tree, segments: &[Segment]) -> Self {
        let pages = tree.above.len();
        let mut readable = vec![false; pages];
        for segment in segments {
            for doc in segment.readable.iter() {
                if let Some(is_readable) =
                    tree.place(segment, doc).and_then(|at| readable.get_mut(at))
                {
                    *is_readable = true;
                }
            }
        }
        Self {
            tree,
            readable,
            titles: vec![TermSet::NONE; pages],
            known: vec![None; pages],
        }
    }

    /// The title of a page has this term.
    pub(crate) fn hear(&mut self, segment: &Segment, doc: DocId, term: usize) {
        let place = self.tree.place(segment, doc);
        if let Some(titles) = place.and_then(|at| self.titles.get_mut(at)) {
            titles.insert(term);
        }
    }

    /// The terms that the titles above a page have.
    pub(crate) fn above(&mut self, segment: &Segment, doc: DocId) -> TermSet {
        let Some(from) = self.tree.place(segment, doc) else {
            return TermSet::NONE;
        };
        // Up to the top, or to a page of which it is known. An index that is behind can say of two pages that each is in
        // the other one: that way ends where it comes back.
        let mut way = vec![from];
        while let Some(last) = way.last().copied()
            && self.known.get(last).copied().flatten().is_none()
            && let Some(up) = self.up(last)
            && !way.contains(&up)
        {
            way.push(up);
        }
        // And down again.
        for page in way.into_iter().rev() {
            if self.known.get(page).copied().flatten().is_some() {
                continue;
            }
            let above = self.up(page).map_or(TermSet::NONE, |up| {
                let titles = self.titles.get(up).copied().unwrap_or_default();
                titles.with(self.known.get(up).copied().flatten().unwrap_or_default())
            });
            if let Some(known) = self.known.get_mut(page) {
                *known = Some(above);
            }
        }
        self.known.get(from).copied().flatten().unwrap_or_default()
    }

    /// The page that a page is in, if this person can read that one.
    fn up(&self, page: usize) -> Option<usize> {
        let up = self.tree.above(page)?;
        self.readable.get(up).copied()?.then_some(up)
    }
}
