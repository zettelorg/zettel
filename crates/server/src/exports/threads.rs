//! The threads of comments on a page of an export, read one part at a time by the functions that show them to
//! a reader everywhere else: there is no rule of its own here about who reads a comment.

use std::collections::VecDeque;

use zettel_api::{Comment, CommentId, Person, Thread, ThreadId, ThreadState};
use zettel_db::{Db, DbError, PageAccess, Refusal};
use zettel_export::ThreadRecord;

/// The states in the order in which an export has the threads of a page.
const STATES: [ThreadState; 2] = [ThreadState::Open, ThreadState::Resolved];

/// Where the list of a page's threads goes on.
#[derive(Debug, Clone, Copy)]
struct Next {
    /// The place in [`STATES`].
    state: usize,
    after: Option<ThreadId>,
}

/// The threads of one page on their way into an export. It holds one part of the list, which is up to 25
/// threads with two comments each, and never the comments of more than one thread.
#[derive(Debug)]
pub(super) struct Threads {
    /// Read and not written yet, oldest first.
    waiting: VecDeque<Thread>,
    /// `None` once the last part of the list was read.
    next: Option<Next>,
    /// What the people of the parts are called that were read, until somebody takes them.
    people: Vec<Person>,
}

/// A thread with all of its comments, and what the people are called whom those name.
#[derive(Debug)]
pub(super) struct Whole {
    pub(super) thread: ThreadRecord,
    pub(super) people: Vec<Person>,
}

impl Threads {
    /// Reads the first threads of a page, as its reader may read them now. `None` for a page without any.
    ///
    /// # Errors
    ///
    /// What [`Db::threads`] refuses: the page is gone or closed to the reader.
    pub(super) async fn begin(db: &Db, page: &PageAccess) -> Result<Option<Self>, DbError> {
        let mut threads = Self {
            waiting: VecDeque::new(),
            next: Some(Next {
                state: 0,
                after: None,
            }),
            people: Vec::new(),
        };
        threads.fill(db, page).await?;
        Ok(Some(threads).filter(|threads| !threads.waiting.is_empty()))
    }

    /// Reads parts of the list until one has a thread, or the list is at its end.
    async fn fill(&mut self, db: &Db, page: &PageAccess) -> Result<(), DbError> {
        while let (true, Some(Next { state, after })) = (self.waiting.is_empty(), self.next) {
            let Some(in_state) = STATES.get(state).copied() else {
                self.next = None;
                break;
            };
            let part = db
                .threads(page.scope(), page.page_id(), in_state, after)
                .await?;
            self.next = Some(match part.next {
                Some(last) => Next {
                    state,
                    after: Some(last),
                },
                None => Next {
                    state: state + 1,
                    after: None,
                },
            });
            self.waiting = part.threads.into();
            self.people.extend(part.named.people);
        }
        Ok(())
    }

    /// The next thread with all of its comments, or `None` after the last one. A thread that was deleted since
    /// the list was read is not there.
    ///
    /// # Errors
    ///
    /// As for [`Threads::begin`].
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
            let mut people = std::mem::take(&mut self.people);
            match comments(db, page, &thread).await {
                Ok((comments, named)) => {
                    people.extend(named);
                    let Thread {
                        id, anchor, status, ..
                    } = thread;
                    let thread = ThreadRecord {
                        id,
                        anchor,
                        status,
                        comments,
                    };
                    return Ok(Some(Whole { thread, people }));
                }
                Err(DbError::Refused(Refusal::NO_THREAD)) => self.people = people,
                Err(error) => return Err(error),
            }
        }
    }
}

/// All comments of a thread, oldest first, with what their people are called if they were read for it. A
/// thread shows its first comment and its last by itself: only one with more is asked for, in parts.
async fn comments(
    db: &Db,
    page: &PageAccess,
    thread: &Thread,
) -> Result<(Vec<Comment>, Vec<Person>), DbError> {
    if thread.replies <= 1 {
        let ends = [Some(&thread.first), thread.last.as_ref()];
        return Ok((ends.into_iter().flatten().cloned().collect(), Vec::new()));
    }
    let (mut comments, mut people) = (Vec::new(), Vec::new());
    let mut after: Option<CommentId> = None;
    loop {
        let part = db
            .thread(page.scope(), (page.page_id(), thread.id), after)
            .await?;
        comments.extend(part.comments);
        people.extend(part.named.people);
        match part.next {
            Some(next) => after = Some(next),
            None => return Ok((comments, people)),
        }
    }
}
