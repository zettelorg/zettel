//! Loading a page.

use std::sync::Arc;

use zettel_collab::{BodyId, CloseReason, OpenBody, Room, SaveSlot};
use zettel_db::body::Opened;
use zettel_doc::engine::{ClientId, OctoEngine};

use super::footprint::{Footprint, Shares};
use crate::collab::damage::mark_unreadable;
use crate::collab::memory::{Load, Party, Purpose, ROOM};
use crate::collab::registry::Handle;
use crate::collab::settle::{self, Settled, Work};
use crate::collab::{Rooms, USUALLY, now, stored_bytes, weigh, weigh_stored};
use crate::{CpuPanic, Lane};

/// A page that was loaded, and the room it takes.
pub(super) struct OpenRoom {
    pub(super) room: Box<Room<OctoEngine>>,
    pub(super) body: BodyId,
    pub(super) footprint: Footprint,
}

/// What was read of a page, with the memory for its document.
struct Read {
    body: OpenBody,
    load: Load,
    weight: usize,
}

/// The page takes this, for which there was not enough. With a log it can be much less in the end: that is weighed as
/// if nothing in it had been deleted.
struct Larger {
    weight: usize,
    has_log: bool,
}

enum Found {
    Page(Box<Read>),
    /// It would not fit an empty server.
    TooLarge {
        weight: usize,
    },
    /// The same, but for its log.
    PerhapsTooLarge,
}

impl Found {
    /// Whether settling the page could not show that it is smaller than it seems. One that opens can still seem too
    /// large to be sent to anybody.
    fn is_known(&self, rooms: &Rooms) -> bool {
        match self {
            Self::Page(read) => {
                let content = &read.body.content;
                content.log.is_empty() || stored_bytes(content) <= rooms.pools.moving.most()
            }
            Self::TooLarge { .. } => true,
            Self::PerhapsTooLarge => false,
        }
    }
}

pub(super) async fn open(rooms: &Rooms, handle: &Arc<Handle>) -> Result<OpenRoom, CloseReason> {
    tokio::select! {
        opened = load(rooms, handle) => opened,
        // Nobody has anything unsaved here yet, so it can be given up at any time.
        why = rooms.closing() => Err(why),
    }
}

async fn load(rooms: &Rooms, handle: &Arc<Handle>) -> Result<OpenRoom, CloseReason> {
    // The room before this one may have gone in the middle of a save. The database waits too, for one that
    // has got as far as that.
    rooms.saver.has_ended(handle.body.page_id()).await;
    let mut found = read_once_it_fits(rooms, handle).await?;
    if !found.is_known(rooms) {
        // Nobody holds a page while they wait for memory.
        drop(found);
        *handle.shares() = Shares::default();
        // Settled, it has no log, and then it is known. In the background a page is settled only if it was changed
        // since, so whoever waited for that could wait for ever.
        let settled = settle::settle(rooms, handle.body, Work::of_closed_page()).await;
        if let Settled::Ended(why) = settled {
            return Err(why);
        }
        found = read_once_it_fits(rooms, handle).await?;
    }
    let Read { body, load, weight } = match found {
        Found::Page(read) => *read,
        Found::TooLarge { weight } => {
            let page = handle.body.page_id().0;
            tracing::error!(?page, weight, "a page is too large for this server");
            return Err(CloseReason::TooLargeHere);
        }
        Found::PerhapsTooLarge => return Err(CloseReason::Busy),
    };
    let id = body.body;
    handle.resize(&body.content);
    let (settings, now) = (rooms.settings.clone(), now());
    let made = rooms.cpu.run(Lane::Interactive, move || {
        Room::open(body, ClientId::random(), settings, now).map(Box::new)
    });
    match made.await {
        Ok(Ok(room)) => Ok(OpenRoom {
            room,
            body: id,
            footprint: Footprint::new(rooms.pools.open.clone(), Arc::clone(handle), load, weight),
        }),
        Ok(Err(error)) => {
            mark_unreadable(rooms, handle.body, id.generation, &error).await;
            Err(CloseReason::Unreadable)
        }
        Err(panic) => {
            report(handle, panic, "loading a page has a fault");
            Err(CloseReason::Restarting)
        }
    }
}

/// Reads the page when there is enough memory for it, unless there can never be.
async fn read_once_it_fits(rooms: &Rooms, handle: &Handle) -> Result<Found, CloseReason> {
    // Whoever waits for it shares it, and there can be more of them while it is read.
    let party = || Party {
        workspace: handle.body.workspace_id(),
        accounts: handle.people(),
    };
    // An error would only mean that there is no limit.
    let turn = rooms.budgets.openings.line(party().workspace).turn().await;
    let stored = rooms.store.body_bytes(handle.body).await;
    drop(turn);
    let stored = stored.map_err(|error| cannot_open(handle, error))?;
    let most = rooms.pools.open.most().saturating_sub(ROOM);
    // Only the reading shows whether it is really too large.
    let mut expected = (stored * USUALLY).min(most);
    loop {
        let bytes = ROOM + expected;
        let load = rooms.claim_among(party, Purpose::Have, bytes).await?;
        // Said at once. While nobody knows whose it is, whoever has the most seems to have nothing that could go, and
        // somebody with less would lose a page instead.
        *handle.shares() = Shares::among(&party().accounts, bytes);
        let Larger { weight, has_log } = match read(rooms, handle, load).await? {
            Ok(read) => return Ok(Found::Page(Box::new(read))),
            Err(larger) => larger,
        };
        *handle.shares() = Shares::default();
        if weight > most {
            return Ok(if has_log {
                Found::PerhapsTooLarge
            } else {
                Found::TooLarge { weight }
            });
        }
        // Once more, when there is enough for it. So nobody holds a page while they wait for memory.
        expected = weight.max(expected);
    }
}

/// Reads the page, if `load` is enough for it, or else says what it takes.
async fn read(
    rooms: &Rooms,
    handle: &Handle,
    mut load: Load,
) -> Result<Result<Read, Larger>, CloseReason> {
    // An error would only mean that there is no limit.
    let workspace = handle.body.workspace_id();
    let turn = rooms.budgets.openings.line(workspace).turn().await;
    let opened = rooms.store.open_body(handle.body).await;
    drop(turn);
    let body = match opened {
        Ok(Opened::Body(body)) => body,
        Ok(Opened::Damaged(_)) => return Err(CloseReason::Unreadable),
        Ok(Opened::Gone) => return Err(CloseReason::Gone),
        Err(error) => return Err(cannot_open(handle, error)),
    };
    let bytes = stored_bytes(&body.content);
    let of = |body: &OpenBody| weigh_stored(&body.content);
    let weighed = weigh(&rooms.cpu, Lane::Interactive, body, bytes, of).await;
    let (body, weight) = weighed.map_err(|panic| {
        report(handle, panic, "weighing a page has a fault");
        CloseReason::Restarting
    })?;
    let takes = ROOM + weight;
    // At once or not at all: this has a whole page in its hands, which others wait for.
    if takes > load.amount() && !load.grow_to(workspace, takes) {
        let has_log = !body.content.log.is_empty();
        return Ok(Err(Larger { weight, has_log }));
    }
    load.set(takes);
    Ok(Ok(Read { body, load, weight }))
}

fn report(handle: &Handle, panic: CpuPanic, what: &str) {
    let page = handle.body.page_id().0;
    tracing::error!(error = ?anyhow::Error::from(panic), ?page, "{what}");
}

fn cannot_open(handle: &Handle, error: zettel_db::DbError) -> CloseReason {
    tracing::warn!(error = ?anyhow::Error::from(error), page = ?handle.body.page_id().0, "a page cannot be opened");
    CloseReason::Restarting
}

impl OpenRoom {
    pub(super) fn slot(&self) -> Arc<SaveSlot> {
        self.room.slot()
    }
}
