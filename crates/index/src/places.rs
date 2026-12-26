//! Where a word stands on readable pages.

use std::fmt;

use tantivy::postings::{Postings as _, SegmentPostings};
use tantivy::{DocId, DocSet as _, TERMINATED};

use crate::docs::Docs;

/// The places of one token, page after page.
pub(crate) struct Places<'s> {
    readable: &'s Docs,
    postings: SegmentPostings,
    places: Vec<u32>,
}

impl<'s> Places<'s> {
    pub(crate) fn new(readable: &'s Docs, postings: SegmentPostings) -> Self {
        Self {
            readable,
            postings,
            places: Vec::new(),
        }
    }

    /// Where the token stands on `doc`, in order. Nowhere if that page cannot be read. The pages have to be
    /// asked for in order.
    pub(crate) fn on(&mut self, doc: DocId) -> &[u32] {
        self.places.clear();
        if self.readable.has(doc) {
            if self.postings.doc() < doc {
                self.postings.seek(doc);
            }
            if self.postings.doc() == doc {
                self.postings.positions(&mut self.places);
            }
        }
        &self.places
    }

    /// Passes on the places on each readable page that is in `docs`.
    pub(crate) fn each(mut self, docs: &Docs, mut visit: impl FnMut(DocId, &[u32])) {
        while self.postings.doc() != TERMINATED {
            let doc = self.postings.doc();
            if docs.has(doc) {
                visit(doc, self.on(doc));
            }
            self.postings.advance();
        }
    }
}

impl fmt::Debug for Places<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Places").finish_non_exhaustive()
    }
}
