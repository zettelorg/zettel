//! What is made of a page after it was edited: its blocks and text for search and plain reads, a snapshot
//! that takes the place of a long log, and a version to come back to.
//!
//! It works on what is stored and not on the document of a room. So a room never waits for it, a snapshot
//! holds only what is saved, and the same work repairs pages after a crash.

use std::sync::Arc;

use tokio::sync::OwnedSemaphorePermit;
use zettel_api::VersionCause;
use zettel_collab::{
    CloseReason, Generation, LogEntry, LogSeq, Position, SettleNews, SettleWish, SnapshotNews,
    StateVector, StoredBody, StoredUpdate,
};
use zettel_db::DbError;
use zettel_db::body::{
    BodyRef, NewRevision, NewSnapshot, Opened, PageContent, Projection, ReadBody,
};
use zettel_doc::blocks::read;
use zettel_doc::engine::{
    ClientId, DocEngine as _, Fault, LoadError, OctoEngine, Snapshot, SnapshotError, Stored,
    weigh_document,
};
use zettel_doc::schema::engine_config;

use super::damage::mark_unreadable;
use super::memory::Job;
use super::registry::Handle;
use super::{Rooms, USUALLY, stored_bytes, weigh, weigh_stored};
use crate::{CpuPanic, Lane};

/// What to make, and for whom.
#[derive(Debug)]
pub(super) struct Work {
    room: Option<(Arc<Handle>, Generation)>,
    /// What was stored when somebody asked for it.
    through: LogSeq,
    snapshot: bool,
    revision: bool,
}

impl Work {
    pub(super) fn of_room(room: &Arc<Handle>, generation: Generation, wish: SettleWish) -> Self {
        Self {
            room: Some((Arc::clone(room), generation)),
            through: wish.through,
            snapshot: wish.snapshot,
            revision: wish.revision,
        }
    }

    /// Everything, for a page that nobody has open.
    pub(super) fn of_closed_page() -> Self {
        Self {
            room: None,
            through: LogSeq::START,
            snapshot: true,
            revision: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Settled {
    News(SettleNews),
    /// The page is gone, has another document, or cannot be read, so a room for it has no use any more.
    Ended(CloseReason),
}

/// Why nothing came of it this time.
#[derive(Debug, thiserror::Error)]
pub(super) enum Trouble {
    #[error(transparent)]
    Database(#[from] DbError),
    #[error(transparent)]
    Panic(#[from] CpuPanic),
    #[error(transparent)]
    Document(#[from] Fault),
    #[error("less is stored than was saved")]
    Behind,
}

/// What was made of the stored page.
struct Made {
    state_vector: StateVector,
    content: PageContent,
    snapshot: Option<Result<Snapshot, SnapshotError>>,
    /// The memory that the document takes. `None` if it is not known better than from its log.
    weight: Option<usize>,
}

pub(super) async fn settle(rooms: &Rooms, body: BodyRef, work: Work) -> Settled {
    match job(rooms, body, work).await {
        Ok(settled) => settled,
        Err(trouble) => {
            let page = body.page_id().0;
            tracing::warn!(error = ?anyhow::Error::from(trouble), ?page, "a page is settled later");
            Settled::News(SettleNews::Failed)
        }
    }
}

/// What was read of a page, with the memory for a job on it.
pub(super) struct Read {
    pub(super) opened: Opened<ReadBody>,
    pub(super) weight: usize,
    pub(super) memory: Arc<Job>,
    /// Until the end of the job, because it also writes.
    pub(super) turn: Option<OwnedSemaphorePermit>,
}

async fn job(rooms: &Rooms, body: BodyRef, work: Work) -> Result<Settled, Trouble> {
    let expected = match &work.room {
        Some((room, _)) => room.shares().all(),
        None => rooms.store.body_bytes(body).await? * USUALLY,
    };
    // It is held until the end, because what was made is there until then.
    let Read {
        opened,
        weight,
        memory,
        turn: _turn,
    } = read_in_turn(rooms, body, expected).await?;
    let ReadBody {
        body: id,
        content,
        last,
    } = match opened {
        Opened::Body(stored) => stored,
        Opened::Damaged(_) => return Ok(Settled::Ended(CloseReason::Unreadable)),
        Opened::Gone => return Ok(Settled::Ended(CloseReason::Gone)),
    };
    let is_other = |(_, known): &(_, Generation)| *known != id.generation;
    if work.room.as_ref().is_some_and(is_other) {
        return Ok(Settled::Ended(CloseReason::StartedOver));
    }
    if last.seq < work.through {
        return Err(Trouble::Behind);
    }
    if let Some((room, _)) = &work.room {
        room.resize(&content);
    }
    let bytes = stored_bytes(&content);
    let at = Position::new(id.generation, last);
    let replaces = snapshot_end(&content, last);
    let wants_snapshot = work.snapshot && !content.log.is_empty();
    // It goes on when nobody waits for it any more, and still takes its memory.
    let held = Arc::clone(&memory);
    let made = rooms.cpu.run(Lane::Settle, move || {
        let made = make(&content, wants_snapshot);
        drop((content, held));
        made
    });
    let made = match made.await? {
        Ok(made) => made,
        Err(LoadError::Fault(fault)) => return Err(fault.into()),
        Err(error @ (LoadError::Snapshot(_) | LoadError::LogEntry { .. })) => {
            mark_unreadable(rooms, body, id.generation, &error).await;
            return Ok(Settled::Ended(CloseReason::Unreadable));
        }
    };
    let weight = made.weight.unwrap_or(weight);
    if let Some((room, _)) = &work.room
        && let Some(theirs) = room.how_far(at.into(), weight).await
        && theirs != made.state_vector
    {
        let page = body.page_id().0;
        tracing::error!(?page, "a room has another document than the database");
        return Ok(Settled::News(SettleNews::Diverged));
    }
    let kept = store_content(rooms, body, at, made.content, work.revision).await?;
    if kept == Version::Later {
        // What there is to read is stored. The rest is done again with the version.
        return Ok(Settled::News(SettleNews::Failed));
    }
    let snapshot = made.snapshot.map(|snapshot| {
        snapshot.map(|snapshot| NewSnapshot {
            generation: id.generation,
            replaces,
            through: last,
            snapshot,
        })
    });
    let news = store_snapshot(rooms, body, snapshot).await?;
    if let (Some((room, _)), SnapshotNews::Stored { bytes: after }) = (&work.room, news) {
        room.has_snapshot(bytes, after);
    }
    drop(memory);
    Ok(Settled::News(SettleNews::Done(news)))
}

/// Reads the page when there is memory for a job on it, and a connection. How large it is turns out only then: if the
/// memory is not enough, it goes away again, and is read once more when there is enough.
pub(super) async fn read_in_turn(
    rooms: &Rooms,
    body: BodyRef,
    mut expected: usize,
) -> Result<Read, Trouble> {
    loop {
        let memory = rooms.pools.jobs.claim(expected).await;
        // An error would only mean that there is no limit.
        let turn = Arc::clone(&rooms.budgets.settling).acquire_owned().await;
        let opened = rooms.store.read_body(body).await?;
        let (opened, weight) = match opened {
            Opened::Body(stored) => {
                let bytes = stored_bytes(&stored.content);
                let of = |stored: &ReadBody| weigh_stored(&stored.content);
                let (stored, weight) = weigh(&rooms.cpu, Lane::Settle, stored, bytes, of).await?;
                (Opened::Body(stored), weight)
            }
            Opened::Damaged(damaged) => (Opened::Damaged(damaged), 0),
            Opened::Gone => (Opened::Gone, 0),
        };
        if memory.covers(weight) {
            return Ok(Read {
                opened,
                weight,
                memory: Arc::new(memory),
                turn: turn.ok(),
            });
        }
        expected = weight.max(expected);
    }
}

/// The last entry that is in the snapshot: the log goes on from there without a gap.
fn snapshot_end(content: &StoredBody, last: LogEntry) -> LogSeq {
    let entries = u32::try_from(content.log.len()).unwrap_or(u32::MAX);
    LogSeq::new(last.seq.get().saturating_sub(entries))
}

/// The document that is stored like this, to read it.
pub(crate) fn load(content: &StoredBody) -> Result<OctoEngine, LoadError> {
    let stored = Stored {
        snapshot: content.snapshot.as_deref(),
        log: content.log.iter().map(StoredUpdate::as_bytes).collect(),
    };
    OctoEngine::load(ClientId::random(), &stored, engine_config())
}

fn make(content: &StoredBody, wants_snapshot: bool) -> Result<Made, LoadError> {
    let document = load(content)?;
    let content = PageContent::new(read(&document.tree()?));
    let snapshot = wants_snapshot.then(|| document.encode_snapshot());
    let weight = match &snapshot {
        Some(Ok(snapshot)) => weigh_document(snapshot.as_bytes()),
        // In one piece, without what the log has twice.
        Some(Err(_)) | None => document
            .diff(&[0])
            .ok()
            .and_then(|all| weigh_document(&all)),
    };
    Ok(Made {
        state_vector: StateVector::new(document.state_vector()?.into()),
        content,
        snapshot,
        weight,
    })
}

/// What became of the version that was wished for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Version {
    /// It is kept, or none was wished for.
    Settled,
    /// Somebody replaces the text just now, and may take a version back: this one would rest on that.
    Later,
}

async fn store_content(
    rooms: &Rooms,
    body: BodyRef,
    at: Position,
    content: PageContent,
    wants_revision: bool,
) -> Result<Version, DbError> {
    // A copy costs nothing: the projection and the version share it.
    let version = wants_revision.then(|| content.clone());
    let projection = Projection { at, content };
    rooms.store.store_projection(body, projection).await?;
    let Some(content) = version else {
        return Ok(Version::Settled);
    };
    let Some(turn) = rooms.versions.free(body) else {
        return Ok(Version::Later);
    };
    let revision = NewRevision {
        at,
        cause: VersionCause::Auto,
        content,
    };
    rooms.store.capture_revision(&turn, revision).await?;
    Ok(Version::Settled)
}

async fn store_snapshot(
    rooms: &Rooms,
    body: BodyRef,
    snapshot: Option<Result<NewSnapshot, SnapshotError>>,
) -> Result<SnapshotNews, DbError> {
    let new = match snapshot {
        None => return Ok(SnapshotNews::None),
        Some(Ok(new)) => new,
        Some(Err(error)) => {
            // Its log is kept, and is a good copy.
            let page = body.page_id().0;
            tracing::warn!(%error, ?page, "a page can have no snapshot");
            return Ok(SnapshotNews::Refused);
        }
    };
    let bytes = new.snapshot.as_bytes().len();
    let is_stored = rooms.store.store_snapshot(body, new).await?;
    Ok(if is_stored {
        SnapshotNews::Stored { bytes }
    } else {
        SnapshotNews::None
    })
}
