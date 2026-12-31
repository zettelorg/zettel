//! The threads of comments on a page of an export, read by the functions that show them to a reader everywhere
//! else: there is no rule of its own here about who reads a comment.
//!
//! The list says which threads there are, in parts. Each thread is then read when its turn comes, as a page is,
//! however short it is: an export can take long, and what was deleted or resolved meanwhile is as it is now.

use std::collections::VecDeque;

use zettel_api::{PartOf, Person, Thread, ThreadId};
use zettel_db::{Db, DbError, PageAccess, Refusal};
use zettel_export::ThreadRecord;

/// What of the list of a page's threads is still to read.
#[derive(Debug, Clone, Copy)]
enum Rest {
    /// What follows this thread, or all of it.
    After(Option<ThreadId>),
    /// Nothing: its last part was read.
    Nothing,
}

/// The threads of one page on their way into an export. It holds the ids of one part of the list, which is up
/// to 25, and never the comments of more than one thread.
#[derive(Debug)]
pub(super) struct Threads {
    /// Listed and not written yet, oldest first.
    waiting: VecDeque<ThreadId>,
    rest: Rest,
}

/// A thread with all of its comments, and what the people are called whom those name.
#[derive(Debug)]
pub(super) struct Whole {
    pub(super) thread: ThreadRecord,
    pub(super) people: Vec<Person>,
}

impl Threads {
    /// Reads which threads a page has first, as its reader may read them now. `None` for a page without any
    /// that they can read, which is one statement.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub(super) async fn begin(db: &Db, page: &PageAccess) -> Result<Option<Self>, DbError> {
        let mut threads = Self {
            waiting: VecDeque::new(),
            rest: Rest::After(None),
        };
        threads.fill(db, page).await?;
        Ok(Some(threads).filter(|threads| !threads.waiting.is_empty()))
    }

    /// Reads the next part of the list once every thread of the last one was taken.
    async fn fill(&mut self, db: &Db, page: &PageAccess) -> Result<(), DbError> {
        let (true, Rest::After(after)) = (self.waiting.is_empty(), self.rest) else {
            return Ok(());
        };
        let part = db.threads_of(page, PartOf::behind(after)).await?;
        self.rest = match part.next {
            Some(last) => Rest::After(Some(last)),
            None => Rest::Nothing,
        };
        self.waiting = part.items.iter().map(|thread| thread.id).collect();
        Ok(())
    }

    /// The next thread as it is now, with all of its comments, or `None` after the last one. A thread that was
    /// deleted since the list was read is not there.
    ///
    /// # Errors
    ///
    /// What [`Db::threads_of`] and [`Db::thread`] refuse: the page is gone or closed to the reader.
    pub(super) async fn next(
        &mut self,
        db: &Db,
        page: &PageAccess,
    ) -> Result<Option<Whole>, DbError> {
        loop {
            self.fill(db, page).await?;
            let Some(thread) = self.waiting.pop_front() else {
                return Ok(None);
            };
            match whole(db, page, thread).await {
                Ok(whole) => return Ok(Some(whole)),
                Err(DbError::Refused(Refusal::NO_THREAD)) => {}
                Err(error) => return Err(error),
            }
        }
    }
}

/// A thread with all of its comments, oldest first, read in parts, and what their people are called. What the
/// thread is about and whether it is resolved is what its last part says.
async fn whole(db: &Db, page: &PageAccess, thread: ThreadId) -> Result<Whole, DbError> {
    let at = (page.page_id(), thread);
    let (mut comments, mut people) = (Vec::new(), Vec::new());
    let mut after = None;
    loop {
        let part = db.thread(page.scope(), at, PartOf::behind(after)).await?;
        comments.extend(part.items);
        people.extend(part.named.people);
        if let Some(next) = part.next {
            after = Some(next);
            continue;
        }
        let Thread {
            id, anchor, status, ..
        } = part.thread;
        let thread = ThreadRecord {
            id,
            anchor,
            status,
            comments,
        };
        return Ok(Whole { thread, people });
    }
}
