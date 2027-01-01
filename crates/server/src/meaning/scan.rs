//! The numbers of pages for one search: from memory as far as they are there, and the rest from the database.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use zettel_api::{PageId, WorkspaceId};
use zettel_db::meaning::Meanings;
use zettel_index::Kept;
use zettel_meaning::{Kind, MadeBy, OfComments, OfText, Passages};

use super::cache::{Cache, Moment, Place};
use super::{Meaning, NotUnderstood, READ_AT_ONCE, now};
use crate::Lane;

impl Meaning {
    async fn decode<K: Kind>(
        &self,
        (workspace, made_by): (WorkspaceId, MadeBy),
        stored: Meanings<K>,
    ) -> Result<Decoded<K>, NotUnderstood> {
        let decode = move || Decoded::of(&stored, made_by);
        let decoded = self.shared.cpu.run(Lane::Search, decode).await?;
        if !decoded.damaged.is_empty() {
            self.make_anew(workspace, &decoded.damaged).await;
        }
        Ok(decoded)
    }

    /// What is stored of these is not what was written. Whoever searches gets the others, also if Postgres cannot take it away:
    /// what the model makes of the page is written over it.
    async fn make_anew(&self, workspace: WorkspaceId, pages: &[PageId]) {
        tracing::warn!(
            count = pages.len(),
            "what is stored of the meaning of some pages is damaged, and is made anew"
        );
        if let Err(error) = self.shared.db.forget_meanings(workspace, pages).await {
            tracing::warn!(?error, "what is damaged cannot be taken away");
        }
        self.shared.queue().edited(workspace, pages, now());
        self.shared.more.notify_one();
    }
}

/// One search: what it asks for first is kept the longest.
#[derive(Debug)]
pub struct Scan<'a> {
    pub(super) meaning: &'a Meaning,
    pub(super) workspace: WorkspaceId,
    /// Of whose numbers the question is made: of no others it is told.
    pub(super) made_by: MadeBy,
    pub(super) number: u64,
    /// How many pages it was told of.
    pub(super) texts: AtomicUsize,
    pub(super) comments: AtomicUsize,
}

impl Scan<'_> {
    fn place(&self, told: &AtomicUsize) -> Place {
        Place {
            search: self.number,
            at: told.load(Ordering::Relaxed),
        }
    }

    /// What is known of the texts of the first of these pages, in this order: of as many as there is room for, and of one at
    /// least. `None` for one that was not read yet.
    ///
    /// **Only for pages that somebody can read**, as `ReadableView::nearest` asks for them.
    ///
    /// # Errors
    ///
    /// Fails if the database does.
    pub async fn texts(&self, pages: &[PageId]) -> Result<Vec<Kept<OfText>>, NotUnderstood> {
        let shared = &*self.meaning.shared;
        let of = (self.workspace, self.made_by);
        let first = self.place(&self.texts);
        let sought = Sought::of(&shared.texts, of, (pages, first));
        let known = if sought.missing.is_empty() {
            sought.known()
        } else {
            let _reading = shared.reading.acquire().await.ok();
            // Before the database is asked: what changes meanwhile is not kept as it was.
            let since = shared.texts.now();
            let asked = sought.pages();
            let stored =
                shared
                    .db
                    .text_meanings(self.workspace, &asked, self.made_by, READ_AT_ONCE);
            let decoded = self.meaning.decode(of, stored.await?);
            sought.fill(&shared.texts, decoded.await?, since)
        };
        self.texts.fetch_add(known.len(), Ordering::Relaxed);
        Ok(known)
    }

    /// The same of what people say about them. **Only for somebody who is told that**: these numbers have a cache and a
    /// statement of their own, so that nobody else is slower for them.
    ///
    /// # Errors
    ///
    /// Fails if the database does.
    pub async fn comments(&self, pages: &[PageId]) -> Result<Vec<Kept<OfComments>>, NotUnderstood> {
        let shared = &*self.meaning.shared;
        let of = (self.workspace, self.made_by);
        let first = self.place(&self.comments);
        let sought = Sought::of(&shared.comments, of, (pages, first));
        let known = if sought.missing.is_empty() {
            sought.known()
        } else {
            let _reading = shared.reading.acquire().await.ok();
            // Before the database is asked: what changes meanwhile is not kept as it was.
            let since = shared.comments.now();
            let asked = sought.pages();
            let stored =
                shared
                    .db
                    .comment_meanings(self.workspace, &asked, self.made_by, READ_AT_ONCE);
            let decoded = self.meaning.decode(of, stored.await?);
            sought.fill(&shared.comments, decoded.await?, since)
        };
        self.comments.fetch_add(known.len(), Ordering::Relaxed);
        Ok(known)
    }
}

/// Pages, with what is known of them. `None`: the database has to be asked.
struct Sought<K> {
    of: (WorkspaceId, MadeBy),
    first: Place,
    known: Vec<Option<Kept<K>>>,
    /// Those of which it has to be asked, each with its place in `known`.
    missing: Vec<(usize, PageId)>,
}

impl<K: Kind> Sought<K> {
    fn of(cache: &Cache<K>, of: (WorkspaceId, MadeBy), (pages, first): (&[PageId], Place)) -> Self {
        let known = cache.get(of, pages, first);
        let missing = pages.iter().zip(&known).enumerate();
        let missing = missing.filter(|(_, (_, known))| known.is_none());
        Self {
            of,
            first,
            missing: missing.map(|(at, (page, _))| (at, *page)).collect(),
            known,
        }
    }

    fn pages(&self) -> Vec<PageId> {
        self.missing.iter().map(|(_, page)| *page).collect()
    }

    fn known(self) -> Vec<Kept<K>> {
        self.known.into_iter().map(Option::flatten).collect()
    }

    /// What is known now, up to the first page that there was no room for.
    fn fill(mut self, cache: &Cache<K>, mut read: Decoded<K>, since: Moment) -> Vec<Kept<K>> {
        if let Some((first_left, _)) = self.missing.get(read.asked) {
            self.known.truncate(*first_left);
        }
        let mut new = Vec::new();
        for (at, page) in self.missing.iter().take(read.asked) {
            let passages = read.pages.remove(page);
            if let Some(known) = self.known.get_mut(*at) {
                *known = Some(passages.clone());
            }
            new.push((*page, self.first.after(*at), passages));
        }
        cache.keep(self.of, new, since);
        self.known()
    }
}

/// What the database has said.
struct Decoded<K> {
    /// Of how many pages.
    asked: usize,
    pages: HashMap<PageId, Arc<Passages<K>>>,
    /// What is stored of these is not what was written.
    damaged: Vec<PageId>,
}

impl<K: Kind> Decoded<K> {
    fn of(stored: &Meanings<K>, made_by: MadeBy) -> Self {
        let (mut pages, mut damaged) = (HashMap::new(), Vec::new());
        for (page, stored) in &stored.pages {
            match stored.read(made_by) {
                Ok(passages) => pages.extend(passages.map(|it| (*page, Arc::new(it)))),
                Err(_damaged) => damaged.push(*page),
            }
        }
        Self {
            asked: stored.asked,
            pages,
            damaged,
        }
    }
}
