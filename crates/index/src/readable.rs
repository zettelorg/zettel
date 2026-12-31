//! Which pages somebody can read, segment by segment.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use tantivy::index::SegmentId;
use tantivy::schema::IndexRecordOption;
use tantivy::{DocId, Opstamp, Searcher, SegmentReader};
use uuid::Uuid;
use zettel_api::{AccessListId, PageId};

use crate::docs::Docs;
use crate::edition::Edition;
use crate::effort::{Effort, MOST};
use crate::lists::ReadableLists;
use crate::people::People;
use crate::schema::{Fields, id_term};
use crate::segment::{Segment, each_doc};
use crate::title_words::{AllTitleWords, TitleWords};
use crate::tree::LatestTree;
use crate::view::ReadableView;

/// What was found out for the sets of lists that searched last, with and without comments, the latest at the end.
///
/// Finding the pages of all lists takes long in a large segment, and a segment never changes: pages are
/// only marked as deleted. So after a commit only the new, small segments are read.
#[derive(Debug)]
pub(crate) struct Views {
    pub(crate) limits: Limits,
    known: Mutex<Vec<(ReadableLists, Known)>>,
    title_words: Mutex<AllTitleWords>,
    tree: LatestTree,
}

type Known = HashMap<SegmentId, Part>;

/// The readable pages of one segment.
#[derive(Debug, Clone)]
struct Part {
    /// Deleted ones included.
    all: Arc<Docs>,
    /// As of that time.
    alive: Arc<Docs>,
    deleted: Option<Opstamp>,
}

/// How much is remembered, and how much a search may do.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    /// For how many people at once an index remembers what they can read. Those who share all lists count
    /// once.
    pub(crate) people: usize,
    /// How many pages of answers a view remembers, all words together. What does not fit is read again.
    pub(crate) answers: usize,
    /// How much work one search may be.
    pub(crate) effort: u64,
    /// How much text may wait for a writer, in bytes. It could be ten thousand pages of any length
    /// otherwise.
    pub(crate) waiting: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            people: 64,
            // At most 64 MB.
            answers: 4_000_000,
            effort: MOST,
            waiting: 32_000_000,
        }
    }
}

impl Views {
    pub(crate) fn new(limits: Limits) -> Self {
        Self {
            limits,
            known: Mutex::default(),
            title_words: Mutex::default(),
            tree: LatestTree::default(),
        }
    }

    /// Reads what every search of these segments needs, whoever searches. That is done when they are new, so
    /// that nobody who searches waits for the words of others.
    pub(crate) fn prepare(&self, searcher: &Searcher, fields: &Fields) -> tantivy::Result<()> {
        self.tree.of(searcher)?;
        self.title_words(searcher, fields).map(drop)
    }

    fn title_words(
        &self,
        searcher: &Searcher,
        fields: &Fields,
    ) -> tantivy::Result<Vec<Arc<TitleWords>>> {
        let words = self.title_words.lock();
        let mut words = words.unwrap_or_else(PoisonError::into_inner);
        words.now(searcher.segment_readers(), fields)
    }

    /// What `searcher` has, as somebody may see it who can read some lists without some pages. Only what is
    /// in the lists is remembered: which pages are left out changes from one search to the next.
    pub(crate) fn get(
        &self,
        searcher: &Searcher,
        (lists, without): (&ReadableLists, &HashSet<PageId>),
        fields: &Fields,
        people: People,
    ) -> tantivy::Result<ReadableView> {
        let readers = searcher.segment_readers();
        let title_words = self.title_words(searcher, fields)?;
        let codes = lists.codes();
        let effort = Arc::new(Effort::new(self.limits.effort));
        let mut known = self.known(lists);
        let mut now = Known::new();
        let mut segments = Vec::new();
        for (reader_number, (reader, words)) in readers.iter().zip(title_words).enumerate() {
            let id = reader.segment_id();
            let part = match known.remove(&id) {
                Some(part) if part.deleted == reader.delete_opstamp() => part,
                Some(part) => part.now(reader),
                None => Part {
                    all: Arc::new(in_lists(reader, lists, fields)?),
                    alive: Arc::new(Docs::none(0)),
                    deleted: None,
                }
                .now(reader),
            };
            let alive = left(reader, &part.alive, without, fields)?;
            // A file that has no page for this person is none.
            if !alive.is_empty() {
                let number = (segments.len(), reader_number);
                let shared = (Arc::clone(&codes), Arc::clone(&effort));
                segments.push(Segment::open(number, reader, fields, alive, words, shared)?);
            }
            now.insert(id, part);
        }
        self.remember(lists.clone(), now);
        Ok(ReadableView::new(
            (segments, self.tree.of(searcher)?),
            (*fields, people, lists.comments()),
            self.limits.answers,
            effort,
        ))
    }

    fn known(&self, lists: &ReadableLists) -> Known {
        let views = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        let known = views.iter().find(|(others, _)| others == lists);
        known.map(|(_, known)| known.clone()).unwrap_or_default()
    }

    fn remember(&self, lists: ReadableLists, known: Known) {
        let mut views = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        views.retain(|(others, _)| *others != lists);
        views.push((lists, known));
        if views.len() > self.limits.people {
            views.remove(0);
        }
    }
}

impl Part {
    /// The same without the pages that are deleted now.
    fn now(self, reader: &SegmentReader) -> Self {
        let alive = match reader.alive_bitset() {
            None => Arc::clone(&self.all),
            Some(alive) => {
                let mut docs = Docs::none(reader.max_doc());
                let left = self.all.iter().filter(|doc| alive.is_alive(*doc));
                left.for_each(|doc| docs.insert(doc));
                Arc::new(docs)
            }
        };
        Self {
            alive,
            deleted: reader.delete_opstamp(),
            ..self
        }
    }
}

/// Those of `pages` that are not `without`.
fn left(
    reader: &SegmentReader,
    pages: &Arc<Docs>,
    without: &HashSet<PageId>,
    fields: &Fields,
) -> tantivy::Result<Arc<Docs>> {
    let mut left = Arc::clone(pages);
    if without.is_empty() || pages.is_empty() {
        return Ok(left);
    }
    let docs = Arc::make_mut(&mut left);
    let index = reader.inverted_index(fields.page)?;
    for page in without {
        let term = id_term(fields.page, page.0);
        if let Some(postings) = index.read_block_postings(&term, IndexRecordOption::Basic)? {
            each_doc(postings, |doc| docs.remove(doc));
        }
    }
    Ok(left)
}

fn in_lists(
    reader: &SegmentReader,
    lists: &ReadableLists,
    fields: &Fields,
) -> tantivy::Result<Docs> {
    let mut docs = Docs::none(reader.max_doc());
    let index = reader.inverted_index(fields.list)?;
    for list in lists.iter() {
        let term = id_term(fields.list, list.0);
        if let Some(postings) = index.read_block_postings(&term, IndexRecordOption::Basic)? {
            each_doc(postings, |doc| docs.insert(doc));
        }
    }
    Edition::hidden_from(lists.comments()).leave_out(reader, fields.edition, &mut docs)?;
    Ok(docs)
}

/// Every page of a segment with the list that it is on, also those that are deleted.
pub(crate) fn each_with_list(
    reader: &SegmentReader,
    fields: &Fields,
    mut found: impl FnMut(DocId, AccessListId),
) -> tantivy::Result<()> {
    let index = reader.inverted_index(fields.list)?;
    let mut lists = index.terms().stream()?;
    while lists.advance() {
        // Nothing else is written there.
        let Ok(list) = Uuid::from_slice(lists.key()) else {
            continue;
        };
        let options = IndexRecordOption::Basic;
        let postings = index.read_block_postings_from_terminfo(lists.value(), options)?;
        each_doc(postings, |doc| found(doc, AccessListId(list)));
    }
    Ok(())
}

#[cfg(test)]
#[path = "readable_tests.rs"]
mod tests;
