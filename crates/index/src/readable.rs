//! Which pages somebody can read, segment by segment.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use tantivy::index::SegmentId;
use tantivy::schema::IndexRecordOption;
use tantivy::{Opstamp, Searcher, SegmentReader};

use crate::docs::Docs;
use crate::lists::ReadableLists;
use crate::schema::{Fields, id_term};
use crate::segment::{Segment, each_doc};
use crate::title_words::AllTitleWords;

/// For how many people at once an index remembers what they can read. Those who share all lists count once.
const VIEWS: usize = 64;

/// What was found out for the sets of lists that searched last, the latest at the end.
///
/// Finding the pages of all lists takes long in a large segment, and a segment never changes: pages are
/// only marked as deleted. So after a commit only the new, small segments are read.
#[derive(Debug, Default)]
pub(crate) struct Views {
    known: Mutex<Vec<(ReadableLists, Known)>>,
    title_words: Mutex<AllTitleWords>,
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

impl Views {
    /// The segments that `searcher` has, as somebody may see them.
    pub(crate) fn get(
        &self,
        searcher: &Searcher,
        lists: &ReadableLists,
        fields: &Fields,
    ) -> tantivy::Result<Vec<Segment>> {
        let readers = searcher.segment_readers();
        let title_words = {
            let mut words = self
                .title_words
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            words.now(readers, fields)?
        };
        let mut known = self.known(lists);
        let mut now = Known::new();
        let mut segments = Vec::new();
        for (number, (reader, words)) in readers.iter().zip(title_words).enumerate() {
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
            segments.push(Segment::open(
                number,
                reader,
                fields,
                Arc::clone(&part.alive),
                words,
            )?);
            now.insert(id, part);
        }
        self.remember(lists.clone(), now);
        Ok(segments)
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
        if views.len() > VIEWS {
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
    Ok(docs)
}
