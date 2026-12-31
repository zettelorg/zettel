//! How often public links are opened. It is counted in memory and written down after the answer, all links
//! together in one statement. While that one runs, the next ones add up. Nothing is known here of who it was.
//!
//! It is only shown to people, so it may be late, and what is not written yet is lost with the process.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use uuid::Uuid;

use super::Visitor;
use crate::write::waits_for_nothing;
use crate::{Db, DbError};

/// How long writing may take.
const LIMIT: Duration = Duration::from_secs(5);

/// How many links wait at most. There is one entry for each link that was opened within the last moment.
const ROOM: usize = 10_000;

/// Clones share it.
#[derive(Debug, Clone, Default)]
pub(crate) struct Opened(Arc<Mutex<Notes>>);

#[derive(Debug, Default)]
struct Notes {
    waiting: HashMap<(Uuid, Uuid), i32>,
    is_writing: bool,
}

impl Opened {
    fn notes(&self) -> MutexGuard<'_, Notes> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Counts one more. Says whether a task has to be started.
    fn add(&self, link: (Uuid, Uuid)) -> bool {
        let mut notes = self.notes();
        if notes.waiting.len() >= ROOM && !notes.waiting.contains_key(&link) {
            return false;
        }
        let count = notes.waiting.entry(link).or_default();
        *count = count.saturating_add(1);
        !std::mem::replace(&mut notes.is_writing, true)
    }

    /// All that waits. After `None` the task has to end.
    fn next(&self) -> Option<HashMap<(Uuid, Uuid), i32>> {
        let mut notes = self.notes();
        let waiting = std::mem::take(&mut notes.waiting);
        notes.is_writing = !waiting.is_empty();
        notes.is_writing.then_some(waiting)
    }

    fn give_up(&self) {
        *self.notes() = Notes::default();
    }
}

impl Db {
    /// Counts that a public link was opened just now. Returns at once.
    pub fn note_opened(&self, visitor: &Visitor) {
        let link = (visitor.workspace_id().0, visitor.link_id().0);
        if self.opened.add(link) {
            self.commits.spawn(write_notes(self.clone()));
        }
    }

    async fn add_opened(&self, counts: HashMap<(Uuid, Uuid), i32>) -> Result<(), DbError> {
        let (links, counts): (Vec<_>, Vec<i32>) = counts.into_iter().unzip();
        let (workspaces, links): (Vec<Uuid>, Vec<Uuid>) = links.into_iter().unzip();
        sqlx::query(concat!(
            "UPDATE public_links l
                SET opened = LEAST(l.opened::bigint + new.count, 2147483647)::integer, last_opened_at = now()
               FROM unnest($1::uuid[], $2::uuid[], $3::integer[]) AS new (workspace_id, id, count)
              WHERE l.workspace_id = new.workspace_id AND l.id = new.id AND ",
            waits_for_nothing!(),
        ))
        .bind(workspaces)
        .bind(links)
        .bind(counts)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

/// Writes until nothing is left. If the database is in trouble, it drops the rest, and nothing piles up.
async fn write_notes(db: Db) {
    while let Some(counts) = db.opened.next() {
        let written = tokio::time::timeout(LIMIT, db.add_opened(counts)).await;
        let failure = match written {
            Ok(Ok(())) => continue,
            Ok(Err(error)) => anyhow::Error::from(error),
            Err(elapsed) => elapsed.into(),
        };
        tracing::warn!(error = ?failure, "how often some public links were opened is not written down");
        db.opened.give_up();
        return;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_comes_while_it_is_written_adds_up_and_there_is_an_end() {
        let opened = Opened::default();
        let [one, other] = [(); 2].map(|()| (Uuid::now_v7(), Uuid::now_v7()));
        assert!(opened.add(one), "the first starts a task");
        assert_eq!(opened.next().unwrap(), HashMap::from([(one, 1)]));
        for link in [one, other, one] {
            assert!(!opened.add(link), "one task is enough");
        }
        assert_eq!(
            opened.next().unwrap(),
            HashMap::from([(one, 2), (other, 1)])
        );
        assert!(opened.next().is_none());
        assert!(opened.add(one), "the task had ended");
    }

    #[test]
    fn many_links_do_not_fill_the_memory() {
        let opened = Opened::default();
        for _ in 0..ROOM + 10 {
            opened.add((Uuid::nil(), Uuid::now_v7()));
        }
        assert_eq!(opened.notes().waiting.len(), ROOM);
    }
}
