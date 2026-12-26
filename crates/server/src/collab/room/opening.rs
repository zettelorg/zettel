//! Loading a page.

use std::sync::Arc;

use zettel_collab::{BodyId, CloseReason, OpenBody, Room, SaveSlot, Settings};
use zettel_db::body::Opened;
use zettel_doc::engine::{ClientId, OctoEngine};

use crate::Lane;
use crate::collab::damage::mark_unreadable;
use crate::collab::ledger::Load;
use crate::collab::registry::Handle;
use crate::collab::{EMPTY_WHEN_CROWDED, Rooms, now, stored_bytes};

/// A page that was loaded, and the room it takes.
pub(super) struct OpenRoom {
    pub(super) room: Box<Room<OctoEngine>>,
    pub(super) body: BodyId,
    pub(super) document: Load,
    pub(super) bytes: usize,
}

pub(super) async fn open(rooms: &Rooms, handle: &Handle) -> Result<OpenRoom, CloseReason> {
    tokio::select! {
        opened = load(rooms, handle) => opened,
        // Nobody has anything unsaved here yet, so it can be given up at any time.
        why = rooms.closing() => Err(why),
    }
}

async fn load(rooms: &Rooms, handle: &Handle) -> Result<OpenRoom, CloseReason> {
    let workspace = handle.body.workspace_id();
    // The room before this one may have gone in the middle of a save. The database waits too, for one that
    // has got as far as that.
    rooms.saver.has_ended(handle.body.page_id()).await;
    // An error would only mean that there is no limit.
    let turn = rooms.budgets.openings.line(workspace).turn().await;
    let body = read(rooms, handle).await?;
    let (id, bytes) = (body.body, stored_bytes(&body.content));
    let document = rooms.budgets.document(workspace, handle.opener, bytes);
    let document = document.ok_or(CloseReason::Busy)?;
    let settings = settings(rooms);
    let now = now();
    let made = rooms.cpu.run(Lane::Interactive, move || {
        Room::open(body, ClientId::random(), settings, now).map(Box::new)
    });
    let made = made.await;
    drop(turn);
    match made {
        Ok(Ok(room)) => Ok(OpenRoom {
            room,
            body: id,
            document,
            bytes,
        }),
        Ok(Err(error)) => {
            mark_unreadable(rooms, handle.body, id.generation, &error).await;
            Err(CloseReason::Unreadable)
        }
        Err(panic) => {
            tracing::error!(error = ?anyhow::Error::from(panic), page = ?handle.body.page_id().0, "loading a page has a fault");
            Err(CloseReason::Restarting)
        }
    }
}

async fn read(rooms: &Rooms, handle: &Handle) -> Result<OpenBody, CloseReason> {
    match rooms.store.open_body(handle.body).await {
        Ok(Opened::Body(body)) => Ok(body),
        Ok(Opened::Damaged(_)) => Err(CloseReason::Unreadable),
        Ok(Opened::Gone) => Err(CloseReason::Gone),
        Err(error) => {
            tracing::warn!(error = ?anyhow::Error::from(error), page = ?handle.body.page_id().0, "a page cannot be opened");
            Err(CloseReason::Restarting)
        }
    }
}

fn settings(rooms: &Rooms) -> Settings {
    let mut settings = rooms.settings.clone();
    if rooms.is_crowded() {
        settings.policy.empty = settings.policy.empty.min(EMPTY_WHEN_CROWDED);
    }
    settings
}

impl OpenRoom {
    pub(super) fn slot(&self) -> Arc<SaveSlot> {
        self.room.slot()
    }
}
