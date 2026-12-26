//! What is made of a page after it was edited: its blocks and text for search and plain reads, a snapshot
//! that takes the place of a long log, and a version to come back to.
//!
//! It works on what is stored and not on the document of a room. So a room never waits for it, a snapshot
//! holds only what is saved, and the same work repairs pages after a crash.

use std::sync::Arc;

use tokio::sync::{AcquireError, OwnedSemaphorePermit, Semaphore};
use zettel_collab::{
    CloseReason, Generation, LogEntry, LogSeq, Position, SettleNews, SettleWish, SnapshotNews,
    StateVector, StoredBody, StoredUpdate,
};
use zettel_db::DbError;
use zettel_db::body::{
    BodyRef, NewRevision, NewSnapshot, Opened, PageContent, Projection, ReadBody, RevisionCause,
};
use zettel_doc::blocks::read;
use zettel_doc::engine::{
    ClientId, DocEngine as _, Fault, LoadError, OctoEngine, Snapshot, SnapshotError, Stored,
};
use zettel_doc::schema::engine_config;

use super::damage::mark_unreadable;
use super::registry::Handle;
use super::{Rooms, stored_bytes};
use crate::{CpuPanic, Lane};

/// The database has three connections for this.
const SMALL_AT_ONCE: usize = 2;
/// A page over [`LARGE`] takes up to a few hundred megabytes while it is compared with its snapshot. So
/// only one is done at a time, and small ones do not wait for it.
const LARGE_AT_ONCE: usize = 1;
const LARGE: usize = 4 << 20;

/// Where these jobs wait for their turn.
#[derive(Debug)]
pub(super) struct Settler {
    small: Arc<Semaphore>,
    large: Arc<Semaphore>,
}

impl Default for Settler {
    fn default() -> Self {
        Self {
            small: Arc::new(Semaphore::new(SMALL_AT_ONCE)),
            large: Arc::new(Semaphore::new(LARGE_AT_ONCE)),
        }
    }
}

impl Settler {
    async fn turn(&self, is_large: bool) -> Result<OwnedSemaphorePermit, AcquireError> {
        let lane = if is_large { &self.large } else { &self.small };
        Arc::clone(lane).acquire_owned().await
    }
}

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
enum Trouble {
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

async fn job(rooms: &Rooms, body: BodyRef, work: Work) -> Result<Settled, Trouble> {
    let known = work.room.as_ref().map_or(0, |(room, _)| room.bytes());
    let (opened, _turn) = read_in_turn(rooms, body, known).await?;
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
        room.resize(stored_bytes(&content));
    }
    let at = Position::new(id.generation, last);
    let replaces = snapshot_end(&content, last);
    let wants_snapshot = work.snapshot && !content.log.is_empty();
    let made = rooms
        .cpu
        .run(Lane::Settle, move || make(&content, wants_snapshot));
    let made = match made.await? {
        Ok(made) => made,
        Err(LoadError::Fault(fault)) => return Err(fault.into()),
        Err(error @ (LoadError::Snapshot(_) | LoadError::LogEntry { .. })) => {
            mark_unreadable(rooms, body, id.generation, &error).await;
            return Ok(Settled::Ended(CloseReason::Unreadable));
        }
    };
    if let Some((room, _)) = &work.room
        && let Some(theirs) = room.how_far(at.into()).await
        && theirs != made.state_vector
    {
        let page = body.page_id().0;
        tracing::error!(?page, "a room has another document than the database");
        return Ok(Settled::News(SettleNews::Diverged));
    }
    store_content(rooms, body, at, made.content, work.revision).await?;
    let snapshot = made.snapshot.map(|snapshot| {
        snapshot.map(|snapshot| NewSnapshot {
            generation: id.generation,
            replaces,
            through: last,
            snapshot,
        })
    });
    let news = store_snapshot(rooms, body, snapshot).await?;
    Ok(Settled::News(SettleNews::Done(news)))
}

/// Reads the page when it is its turn. How large a page is that nobody has open turns out only then.
async fn read_in_turn(
    rooms: &Rooms,
    body: BodyRef,
    known: usize,
) -> Result<(Opened<ReadBody>, Option<OwnedSemaphorePermit>), DbError> {
    let is_known_to_be_large = known > LARGE;
    // An error would only mean that there is no limit.
    let turn = rooms.settler.turn(is_known_to_be_large).await.ok();
    let opened = rooms.store.read_body(body).await?;
    let is_large = match &opened {
        Opened::Body(stored) => stored_bytes(&stored.content) > LARGE,
        Opened::Damaged(_) | Opened::Gone => false,
    };
    if is_known_to_be_large || !is_large {
        return Ok((opened, turn));
    }
    // What was read goes away while this waits.
    drop((opened, turn));
    let turn = rooms.settler.turn(true).await.ok();
    Ok((rooms.store.read_body(body).await?, turn))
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
    Ok(Made {
        state_vector: StateVector::new(document.state_vector()?.into()),
        content: PageContent::new(read(&document.tree()?)),
        snapshot: wants_snapshot.then(|| document.encode_snapshot()),
    })
}

async fn store_content(
    rooms: &Rooms,
    body: BodyRef,
    at: Position,
    content: PageContent,
    wants_revision: bool,
) -> Result<(), DbError> {
    // A copy costs nothing: the projection and the version share it.
    let version = wants_revision.then(|| content.clone());
    let projection = Projection { at, content };
    rooms.store.store_projection(body, projection).await?;
    let Some(content) = version else {
        return Ok(());
    };
    let revision = NewRevision {
        at,
        cause: RevisionCause::Auto,
        content,
    };
    rooms.store.capture_revision(body, revision).await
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
