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
use std::collections::HashSet;
use std::sync::Arc;

use zettel_api::{PageId, SpaceId};
use zettel_meaning::{OfComments, OfText, Passages as Of, PieceHash, QueryVector};

use crate::bounds::Coverage;
use crate::broken::{Broken, reading};
use crate::columns::{Key, page_of};
use crate::lists::Comments;
use crate::page::Moment;
use crate::view::ReadableView;
use crate::wanted::{Filters, LookIn, filtered};

/// How many pages are asked for at once, at most.
const AT_ONCE: usize = 2_000;

/// Whoever keeps the numbers of pages.
///
/// Both functions answer for the first of the pages that they are asked about, in this order: for as many as they have room
/// for, and for one at least. `None` is one that no model has read yet. All of these pages can be read by whoever searches,
/// and no other page is ever asked for.
pub trait Passages {
    type Stop: From<Broken>;

    fn of_texts(&mut self, pages: &[PageId]) -> Result<Vec<Kept<OfText>>, Self::Stop>;

    /// What people say about them. This is never asked for somebody who is not told that: so not even the time that it takes
    /// says that somebody has said something.
    fn of_comments(&mut self, pages: &[PageId]) -> Result<Vec<Kept<OfComments>>, Self::Stop>;
}

/// The numbers of one page, if there are some.
pub type Kept<K> = Option<Arc<Of<K>>>;

/// What counts as near, and how much of it is wanted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Nearness {
    /// The least cosine.
    pub least: f32,
    /// The most pages.
    pub pages: usize,
    /// How much is compared of what pages say, in bytes of memory ([`Of::memory`]). It is as much as whoever keeps the numbers
    /// has room for: with more, each search would throw away what the next one needs.
    pub texts: usize,
    /// The same of what people say about them.
    pub comments: usize,
}

/// A page that is near, by the nearest of its passages.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Near {
    pub page: PageId,
    pub cosine: f32,
    pub piece: NearPiece,
    /// How many words the text of the page has.
    pub words: u32,
}

/// What the nearest passage says: whoever cuts the page again finds it by this, unless it was changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NearPiece {
    Text(PieceHash<OfText>),
    Comment(PieceHash<OfComments>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Nearest {
    /// The nearest first. Of several pages whose nearest passages say the same, as of copies, there is one.
    pub pages: Vec<Near>,
    /// Whether every page was compared that could be.
    pub coverage: Coverage,
    /// How many of the pages that were asked for no model has read yet.
    pub unread: usize,
}

impl ReadableView {
    /// The pages that are nearest to what somebody looks for. Nothing if only titles are to be looked at. What is in a space of
    /// `left_out` is as if it were not there: no model reads it, so nobody waits for that.
    pub fn nearest<P: Passages>(
        &self,
        query: &QueryVector,
        passages: &mut P,
        (filters, left_out): (&Filters, &[SpaceId]),
        wanted: Nearness,
    ) -> Result<Nearest, P::Stop> {
        let pages = self.newest(filters, left_out)?;
        let mut found = Found {
            query,
            wanted,
            compared: 0,
            looked_at: 0,
            texts: 0,
            comments: 0,
            has_all_comments: true,
            near: Vec::new(),
            nearest: Nearest {
                pages: Vec::new(),
                coverage: Coverage::Whole,
                unread: 0,
            },
        };
        let mut left = pages.as_slice();
        while !left.is_empty() {
            let part = left.get(..AT_ONCE).unwrap_or(left);
            let ids: Vec<PageId> = part.iter().map(|(page, _)| *page).collect();
            let some = ids.as_slice();
            let texts = passages.of_texts(some)?;
            let some = some.get(..texts.len()).unwrap_or(some);
            let (said, comments) = match self.comments {
                Comments::Told if found.has_all_comments => {
                    (Said::AskedFor, passages.of_comments(some)?)
                }
                Comments::Told | Comments::Withheld => (Said::NotAskedFor, vec![None; some.len()]),
            };
            let some = some.get(..comments.len()).unwrap_or(some);
            left = left.get(some.len()..).unwrap_or_default();
            let before = found.compared + found.looked_at;
            let read = texts.iter().zip(&comments);
            let goes_on = part.iter().zip(read).all(|(page, (text, comments))| {
                found.compare(*page, text.as_deref(), (said, comments.as_deref()))
            });
            reading(|| self.effort_of(found.compared + found.looked_at - before))?;
            if !goes_on || some.is_empty() {
                found.nearest.coverage = Coverage::InPart;
                break;
            }
        }
        Ok(found.best())
    }

    /// The readable pages that the filters let through, the last edited first, each with the number of its words.
    fn newest(
        &self,
        filters: &Filters,
        left_out: &[SpaceId],
    ) -> Result<Vec<(PageId, u32)>, Broken> {
        match filters.look_in {
            LookIn::Everything => {}
            LookIn::Titles => return Ok(Vec::new()),
        }
        let mut pages: Vec<(Reverse<Moment>, Key, u32)> = Vec::new();
        reading(|| {
            for segment in &self.segments {
                let mut docs = filtered(segment, &self.fields, filters)?;
                if !left_out.is_empty() {
                    let spaces: Vec<_> = left_out.iter().map(|space| space.0).collect();
                    docs.leave_out(&segment.with_any(self.fields.space, &spaces)?);
                }
                let columns = &segment.columns;
                pages.extend(docs.iter().map(|doc| {
                    (
                        Reverse(columns.edited(doc)),
                        columns.key(doc),
                        columns.words(doc),
                    )
                }));
            }
            Ok(())
        })?;
        pages.sort_unstable();
        let pages = pages
            .into_iter()
            .map(|(_, key, words)| (page_of(key), words));
        Ok(pages.collect())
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

/// Whether somebody was asked for what people say about a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Said {
    AskedFor,
    NotAskedFor,
}

struct Found<'a> {
    query: &'a QueryVector,
    wanted: Nearness,
    compared: usize,
    /// Pages. How many are asked for at once depends on what there is room for, so that is not counted.
    looked_at: usize,
    /// The memory of all that was compared: see [`Nearness`].
    texts: usize,
    comments: usize,
    /// What people say about older pages is not compared once there is no room for it.
    has_all_comments: bool,
    near: Vec<Near>,
    nearest: Nearest,
}

impl Found<'_> {
    /// `false` if there is no room for the page, nor for any after it.
    fn compare(
        &mut self,
        page: (PageId, u32),
        text: Option<&Of<OfText>>,
        (said, comments): (Said, Option<&Of<OfComments>>),
    ) -> bool {
        self.looked_at += 1;
        self.texts += text.map_or(Of::<OfText>::NONE, Of::memory);
        if self.texts > self.wanted.texts {
            return false;
        }
        let comments = match said {
            Said::AskedFor if self.has_room_for(comments) => comments,
            Said::AskedFor | Said::NotAskedFor => None,
        };
        let Some(text) = text else {
            self.nearest.unread += 1;
            return true;
        };
        self.compared += text.len() + comments.map_or(0, Of::len);
        let text = self.best_of(page, text, NearPiece::Text);
        let comment = comments.and_then(|it| self.best_of(page, it, NearPiece::Comment));
        let best = [text, comment].into_iter().flatten().reduce(nearer);
        self.near
            .extend(best.filter(|best| best.cosine >= self.wanted.least));
        true
    }

    /// That nothing is known of a page is kept as well, so it takes its room here too.
    fn has_room_for(&mut self, comments: Option<&Of<OfComments>>) -> bool {
        if self.has_all_comments {
            self.comments += comments.map_or(Of::<OfComments>::NONE, Of::memory);
            self.has_all_comments = self.comments <= self.wanted.comments;
        }
        if !self.has_all_comments {
            self.nearest.coverage = Coverage::InPart;
        }
        self.has_all_comments
    }

    fn best_of<K: Copy>(
        &self,
        (page, words): (PageId, u32),
        passages: &Of<K>,
        piece: impl Fn(PieceHash<K>) -> NearPiece,
    ) -> Option<Near> {
        // Nothing if another model has made them, which whoever keeps them never gives out.
        let all = self.query.cosines(passages)?;
        let all = all.map(|(hash, cosine)| Near {
            page,
            cosine,
            piece: piece(hash),
            words,
        });
        all.reduce(nearer)
    }

    fn best(mut self) -> Nearest {
        self.near
            .sort_by(|a, b| b.cosine.total_cmp(&a.cosine).then(a.page.0.cmp(&b.page.0)));
        let mut said = HashSet::new();
        self.near.retain(|near| said.insert(near.piece));
        self.near.truncate(self.wanted.pages);
        self.nearest.pages = self.near;
        self.nearest
    }
}
