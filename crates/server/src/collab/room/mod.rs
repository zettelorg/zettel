//! The task of one open page. It gives its [`Room`](zettel_collab::Room) what happens, one thing after
//! another, and does what that answers. Nothing here waits for a socket, and nothing for the database.

mod accounts;
mod jobs;
mod live;
mod opening;
mod outputs;

use std::sync::Arc;

use axum::body::Bytes;
use tokio::sync::{mpsc, oneshot};
use zettel_api::{AccessLevel, BodyPoint, UserId};
use zettel_collab::{CloseReason, EditRefused, Entering, PeerId, Plan, Reserve, StateVector};

use super::Rooms;
use super::ledger::Load;
use super::outbox::Outbox;
use super::registry::{Handle, Stage};
use live::Live;

/// What others say to a room.
#[derive(Debug)]
pub(super) enum ToRoom {
    /// Whoever sends this has said before that they leave with their seat.
    Reserve {
        reserve: Reserve,
        outbox: Outbox,
    },
    Enter(Entering),
    Frame {
        peer: PeerId,
        frame: Bytes,
        /// It counts here until the room has it.
        load: Load,
    },
    Level {
        peer: PeerId,
        level: AccessLevel,
    },
    Leave(PeerId),
    Edit {
        plan: Plan,
        author: UserId,
        reply: oneshot::Sender<Result<BodyPoint, EditRefused>>,
    },
    /// How far the document is, if it is exactly at this entry.
    HowFar {
        point: BodyPoint,
        reply: oneshot::Sender<Option<StateVector>>,
    },
}

/// Why a room does not go on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    /// Nobody was there, and it is out of the registry.
    Evicted,
    Over(CloseReason),
    /// It has a fault of its own.
    Broken,
}

/// Takes the room out of the registry whatever happens, also when it panics. After that whoever is on the
/// page finds that it is gone, and opens a new room.
struct Leaving {
    rooms: Arc<Rooms>,
    handle: Arc<Handle>,
    why: CloseReason,
}

impl Drop for Leaving {
    fn drop(&mut self) {
        self.rooms.registry.forget(&self.handle);
        self.handle.say(Stage::Over(self.why));
    }
}

pub(super) async fn run(rooms: Arc<Rooms>, handle: Arc<Handle>, letters: mpsc::Receiver<ToRoom>) {
    let mut leaving = Leaving {
        rooms: Arc::clone(&rooms),
        handle: Arc::clone(&handle),
        // For a panic.
        why: CloseReason::Restarting,
    };
    let opened = match opening::open(&rooms, &handle).await {
        Ok(opened) => opened,
        Err(why) => {
            leaving.why = why;
            drop(leaving);
            // Whoever has written by now finds out from the stage.
            drop(letters);
            return;
        }
    };
    let mut live = Live::new(rooms, Arc::clone(&handle), opened);
    let end = live.run(letters).await;
    leaving.why = match end {
        End::Over(why) => why,
        End::Evicted | End::Broken => CloseReason::Restarting,
    };
    // First of all: once the room is out of the registry, another one can open, and waits only for the saves
    // that have begun.
    live.saved.end();
    // Before the outboxes: a socket whose room is gone asks why.
    drop(leaving);
    drop(live);
}
