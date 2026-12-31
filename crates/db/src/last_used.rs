//! When credentials were last used, written down after the request has its answer.
//!
//! It is only shown to people, and it ends sessions that nobody uses for 30 days. So it may be late,
//! and it may get lost: with the process, when the database is slow, or when too many wait. The next
//! request with the same credential then writes it down.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use zettel_api::{ApiTokenId, SessionId, WorkspaceId};

use crate::write::waits_for_nothing;
use crate::{ClientInfo, Db, DbError};

/// How old the note of a credential's last use may get before it is written again.
pub(crate) const NOTE_USE_AFTER: Duration = Duration::from_secs(5 * 60);

/// How many credentials wait at most. Uses of others are not written down until there is room.
const ROOM: usize = 1000;

/// How long one of them may take.
const LIMIT: Duration = Duration::from_millis(if cfg!(test) { 300 } else { 5000 });

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Used {
    Session(SessionId),
    Token(WorkspaceId, ApiTokenId),
}

/// The latest use of a credential.
#[derive(Debug)]
struct Use {
    at: Instant,
    ip: Option<String>,
    user_agent: Option<String>,
}

/// What still has to be written. One task at a time does that, and so takes one connection at most.
#[derive(Debug, Clone, Default)]
pub(crate) struct LastUsed {
    notes: Arc<Mutex<Notes>>,
}

#[derive(Debug, Default)]
struct Notes {
    waiting: HashMap<Used, Use>,
    is_writing: bool,
}

impl LastUsed {
    fn notes(&self) -> MutexGuard<'_, Notes> {
        self.notes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Adds a use, in the place of an earlier one of the same credential. Says whether a task has to
    /// be started.
    fn add(&self, what: Used, latest: Use) -> bool {
        let mut notes = self.notes();
        if notes.waiting.len() >= ROOM && !notes.waiting.contains_key(&what) {
            return false;
        }
        notes.waiting.insert(what, latest);
        !std::mem::replace(&mut notes.is_writing, true)
    }

    /// The next one to write. After `None` the task has to end.
    fn next(&self) -> Option<(Used, Use)> {
        let mut notes = self.notes();
        let what = notes.waiting.keys().next().copied();
        let next = what.and_then(|what| notes.waiting.remove_entry(&what));
        notes.is_writing = next.is_some();
        next
    }

    fn give_up(&self) {
        *self.notes() = Notes::default();
    }
}

impl Db {
    /// Writes down that a credential was used just now. Returns at once.
    pub(crate) fn note_use(&self, what: Used, client: ClientInfo<'_>) {
        let latest = Use {
            at: Instant::now(),
            ip: client.ip_text(),
            user_agent: client.short_user_agent(),
        };
        if self.last_used.add(what, latest) {
            self.commits.spawn(write_notes(self.clone()));
        }
    }

    /// Only what still lets somebody in: a session that has gone unused for too long must not come
    /// back because its last use is written late.
    async fn write_note(&self, what: Used, latest: &Use) -> Result<(), DbError> {
        // Postgres takes no nanoseconds.
        let ago = Duration::from_secs(latest.at.elapsed().as_secs());
        match what {
            Used::Session(id) => sqlx::query(concat!(
                "UPDATE sessions s
                    SET last_seen_at = greatest(s.last_seen_at, now() - $2),
                        ip = coalesce($3::text::inet, s.ip),
                        user_agent = coalesce($4, s.user_agent)
                   FROM users u
                  WHERE s.id = $1 AND s.last_seen_at < now() - $5
                    AND s.expires_at > now() AND s.last_seen_at > now() - interval '30 days'
                    AND u.id = s.user_id AND u.disabled_at IS NULL AND ",
                waits_for_nothing!(),
            ))
            .bind(id.0)
            .bind(ago)
            .bind(latest.ip.as_deref())
            .bind(latest.user_agent.as_deref())
            .bind(NOTE_USE_AFTER),
            Used::Token(workspace, id) => sqlx::query(concat!(
                "UPDATE api_tokens t SET last_used_at = greatest(t.last_used_at, now() - $3)
                   FROM users u
                  WHERE t.workspace_id = $1 AND t.id = $2
                    AND coalesce(t.last_used_at, '-infinity') < now() - $4
                    AND t.expires_at > now() AND u.id = t.user_id AND u.disabled_at IS NULL AND ",
                waits_for_nothing!(),
            ))
            .bind(workspace.0)
            .bind(id.0)
            .bind(ago)
            .bind(NOTE_USE_AFTER),
        }
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

/// Writes until nothing is left. If the database is in trouble, it drops the rest: those who come
/// back are noted again, and nothing piles up.
async fn write_notes(db: Db) {
    while let Some((what, latest)) = db.last_used.next() {
        let written = tokio::time::timeout(LIMIT, db.write_note(what, &latest)).await;
        let failure = match written {
            Ok(Ok(())) => continue,
            Ok(Err(error)) => anyhow::Error::from(error),
            Err(elapsed) => elapsed.into(),
        };
        tracing::warn!(error = ?failure, "the last use of some credentials is not written down");
        db.last_used.give_up();
        return;
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Context as _, Result};
    use zettel_test_support::TestDb;
    use zettel_test_support::fixtures::World;

    use super::*;

    fn just_now() -> Use {
        Use {
            at: Instant::now(),
            ip: None,
            user_agent: None,
        }
    }

    #[test]
    fn uses_of_one_credential_are_one_note_and_there_is_an_end() -> Result<()> {
        let last_used = LastUsed::default();
        let ana = Used::Session(SessionId::generate());
        assert!(last_used.add(ana, just_now()), "the first starts a task");
        let latest = Use {
            user_agent: Some("latest".to_owned()),
            ..just_now()
        };
        assert!(!last_used.add(ana, latest), "one task is enough");
        for _ in 0..2 * ROOM {
            last_used.add(Used::Session(SessionId::generate()), just_now());
        }
        assert_eq!(last_used.notes().waiting.len(), ROOM);
        assert!(!last_used.add(ana, just_now()), "there is a place already");

        let mut written = 0;
        while last_used.next().is_some() {
            written += 1;
        }
        assert_eq!(written, ROOM);
        assert!(last_used.add(ana, just_now()), "the task had ended");
        last_used.next().context("one note")?;
        Ok(())
    }

    #[tokio::test]
    async fn a_note_that_cannot_be_written_is_dropped_and_the_next_one_is_not() -> Result<()> {
        let test_db = TestDb::new().await?;
        let world = World::create(&test_db).await?;
        let db = Db::from_pool(test_db.pool().clone());
        let stale = "UPDATE sessions SET last_seen_at = now() - interval '1 hour'";
        test_db.run(stale, &[]).await?;

        let mut lock = test_db.pool().begin().await?;
        sqlx::query("LOCK TABLE sessions IN SHARE MODE")
            .execute(&mut *lock)
            .await?;
        for actor in [&world.both, &world.outsider] {
            db.note_use(Used::Session(actor.session), ClientInfo::default());
        }
        assert_eq!(db.commits.len(), 1);
        db.commits.close();
        db.commits.wait().await;
        assert!(db.last_used.notes().waiting.is_empty());
        lock.rollback().await?;

        // On a busy machine it may take longer than the limit again. Then the next use is noted.
        let fresh = "SELECT user_id::text FROM sessions
                      WHERE last_seen_at > now() - interval '1 minute'";
        let mut found = Vec::new();
        for _ in 0..20 {
            db.note_use(Used::Session(world.both.session), ClientInfo::default());
            db.commits.wait().await;
            found = test_db.texts(fresh, &[]).await?;
            if !found.is_empty() {
                break;
            }
        }
        assert_eq!(found, [Some(world.both.id.0.to_string())]);
        test_db.close().await
    }
}
