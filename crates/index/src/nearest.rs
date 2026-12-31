//! Pages that say what somebody means.
//!
//! The numbers of a page are not in the index. They are kept elsewhere, by whoever knows no rights, and this asks for
//! those of readable pages alone.
//!
//! **Security rule: nothing else compares a question with a passage.** Whoever did would have to know who may read which
//! page, and a list of rights beside this one would lag behind it. `tests/index/nearest.rs` reads the sources of every
//! crate for it. What is hidden is never asked for: not to leave it out afterwards, nor to count it. So neither a result
//! nor the time tells of it.
//!
//! It is exact: every readable page that the filters let through is compared, the ones that were edited last first. If
//! those are more than there is room for, the rest is left out, and the answer says so. That depends on readable pages
//! alone, too.

use std::cmp::Reverse;
use std::sync::Arc;

use zettel_api::PageId;
use zettel_meaning::{OfComments, OfText, PagePassages, Passages as Of, PieceHash, QueryVector};

use crate::bounds::Coverage;
use crate::broken::{Broken, reading};
use crate::columns::{Key, page_of};
use crate::lists::Comments;
use crate::page::Moment;
use crate::view::ReadableView;
use crate::wanted::{Filters, LookIn, filtered};

/// How many pages are asked for at once.
const AT_ONCE: usize = 2_000;

/// Whoever keeps the numbers of pages.
pub trait Passages {
    type Stop: From<Broken>;

    /// Those of each of these pages, in this order. `None` for one that no model has read yet.
    ///
    /// All of these pages can be read by whoever searches, and no other page is ever asked for.
    fn read(&mut self, pages: &[PageId]) -> Result<Vec<Option<Arc<PagePassages>>>, Self::Stop>;
}

/// What counts as near, and how much of it is wanted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Nearness {
    /// The least cosine.
    pub least: f32,
    /// The most pages.
    pub pages: usize,
    /// The most passages that are compared.
    pub passages: usize,
}

/// A page that is near, by the nearest of its passages.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Near {
    pub page: PageId,
    pub cosine: f32,
    pub piece: NearPiece,
}

/// What the nearest passage says: whoever cuts the page again finds it by this, unless it was changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NearPiece {
    Text(PieceHash<OfText>),
    Comment(PieceHash<OfComments>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Nearest {
    /// The nearest first.
    pub pages: Vec<Near>,
    /// Whether every page was compared that could be.
    pub coverage: Coverage,
    /// How many of the pages that were asked for no model has read yet.
    pub unread: usize,
}

impl ReadableView {
    /// The pages that are nearest to what somebody looks for. Nothing if only titles are to be looked at.
    pub fn nearest<P: Passages>(
        &self,
        query: &QueryVector,
        passages: &mut P,
        filters: &Filters,
        wanted: Nearness,
    ) -> Result<Nearest, P::Stop> {
        let pages = self.newest(filters)?;
        let mut found = Found {
            query,
            comments: self.comments,
            wanted,
            compared: 0,
            near: Vec::new(),
            nearest: Nearest {
                pages: Vec::new(),
                coverage: Coverage::Whole,
                unread: 0,
            },
        };
        for some in pages.chunks(AT_ONCE) {
            reading(|| self.effort_of(some.len()))?;
            let read = passages.read(some)?;
            let before = found.compared;
            let goes_on = some
                .iter()
                .zip(read)
                .all(|(page, passages)| found.compare(*page, passages.as_deref()));
            reading(|| self.effort_of(found.compared - before))?;
            if !goes_on {
                break;
            }
        }
        Ok(found.best())
    }

    /// The readable pages that the filters let through, the last edited first.
    fn newest(&self, filters: &Filters) -> Result<Vec<PageId>, Broken> {
        match filters.look_in {
            LookIn::Everything => {}
            LookIn::Titles => return Ok(Vec::new()),
        }
        let mut pages: Vec<(Reverse<Moment>, Key)> = Vec::new();
        reading(|| {
            for segment in &self.segments {
                let docs = filtered(segment, &self.fields, filters)?;
                let columns = &segment.columns;
                pages.extend(
                    docs.iter()
                        .map(|doc| (Reverse(columns.edited(doc)), columns.key(doc))),
                );
            }
            Ok(())
        })?;
        pages.sort_unstable();
        Ok(pages.into_iter().map(|(_, key)| page_of(key)).collect())
    }
}

/// Of two that are as near the first one.
fn nearer(best: Near, next: Near) -> Near {
    if next.cosine > best.cosine {
        next
    } else {
        best
    }
}

struct Found<'a> {
    query: &'a QueryVector,
    comments: Comments,
    wanted: Nearness,
    compared: usize,
    near: Vec<Near>,
    nearest: Nearest,
}

impl Found<'_> {
    /// `false` if there is no room for the page, nor for any after it.
    fn compare(&mut self, page: PageId, passages: Option<&PagePassages>) -> bool {
        let Some(passages) = passages else {
            self.nearest.unread += 1;
            return true;
        };
        let comments = match self.comments {
            Comments::Told => Some(&passages.comments),
            // They are not even counted.
            Comments::Withheld => None,
        };
        let said = comments.map_or(0, |comments| comments.0.len());
        let count = self.compared + passages.text.0.len() + said;
        if count > self.wanted.passages {
            self.nearest.coverage = Coverage::InPart;
            return false;
        }
        self.compared = count;
        let text = self.best_of(page, &passages.text, NearPiece::Text);
        let comment = comments.and_then(|it| self.best_of(page, it, NearPiece::Comment));
        let best = [text, comment].into_iter().flatten().reduce(nearer);
        self.near
            .extend(best.filter(|best| best.cosine >= self.wanted.least));
        true
    }

    fn best_of<K>(
        &self,
        page: PageId,
        passages: &Of<K>,
        piece: impl Fn(PieceHash<K>) -> NearPiece,
    ) -> Option<Near>
    where
        PieceHash<K>: Copy,
    {
        let all = passages.0.iter().map(|passage| Near {
            page,
            cosine: self.query.cosine(&passage.vector),
            piece: piece(passage.hash),
        });
        all.reduce(nearer)
    }

    fn best(mut self) -> Nearest {
        self.near
            .sort_by(|a, b| b.cosine.total_cmp(&a.cosine).then(a.page.0.cmp(&b.page.0)));
        self.near.truncate(self.wanted.pages);
        self.nearest.pages = self.near;
        self.nearest
    }
}
