//! Loading a page.

use std::sync::Arc;

use zettel_collab::{BodyId, CloseReason, OpenBody, Room, SaveSlot};
use zettel_db::body::Opened;
use zettel_doc::engine::{ClientId, OctoEngine};

use super::footprint::Footprint;
use crate::collab::damage::mark_unreadable;
use crate::collab::memory::{Load, Payer, Purpose, ROOM};
use crate::collab::registry::Handle;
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
    let payer = Payer {
        workspace: handle.body.workspace_id(),
        account: handle.opener,
    };
    // An error would only mean that there is no limit.
    let turn = rooms.budgets.openings.line(payer.workspace).turn().await;
    let stored = rooms.store.body_bytes(handle.body).await;
    drop(turn);
    let mut expected = stored.map_err(|error| cannot_open(handle, error))? * USUALLY;
    let Read { body, load, weight } = loop {
        let load = rooms.claim(payer, Purpose::Have, ROOM + expected).await?;
        match read(rooms, handle, payer, load).await? {
            Ok(read) => break read,
            // Once more, when there is enough for it. So nobody holds a page while they wait for memory.
            Err(weight) => expected = weight.max(expected),
        }
    };
    let id = body.body;
    handle.resize(stored_bytes(&body.content));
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

/// Reads the page, if `load` is enough for it, or else says what it takes.
async fn read(
    rooms: &Rooms,
    handle: &Handle,
    payer: Payer,
    mut load: Load,
) -> Result<Result<Read, usize>, CloseReason> {
    // An error would only mean that there is no limit.
    let turn = rooms.budgets.openings.line(payer.workspace).turn().await;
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
    if let Some(more) = takes.checked_sub(load.amount()) {
        // At once or not at all: this has a whole page in its hands, which others wait for.
        match rooms.pools.open.take(payer, Purpose::Have, more) {
            Ok(more) => load.merge(more),
            Err(_shortage) => return Ok(Err(weight)),
        }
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
