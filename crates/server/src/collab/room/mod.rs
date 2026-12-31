//! The task of one open page. It gives its [`Room`] what happens, one thing after another,
//! and does what that answers. Nothing here waits for a socket, and nothing for the database.

mod accounts;
mod alone;
mod footprint;
mod jobs;
mod live;
mod opening;
mod outputs;

use std::sync::Arc;

use axum::body::Bytes;
use tokio::sync::oneshot;
use zettel_api::{AccessLevel, BodyPoint, QuotedWords, UserId};
use zettel_collab::{
    CloseReason, EditRefused, Entering, PeerId, Plan, QuoteRefused, Reserve, Room, StateVector,
};
use zettel_doc::engine::{OctoEngine, TextRange, UpdateWeight};
use zettel_doc::markdown::Names;

use super::memory::Load;
use super::outbox::Outbox;
use super::registry::{Handle, Stage};
use super::{Rooms, SMALL};
use crate::Lane;
use crate::http::lines::Turn;
pub(crate) use alone::TimeAlone;
pub(super) use alone::{Alone, Letters};
pub(super) use footprint::Shares;
use live::Live;

/// Somebody who was looked up comes in.
#[derive(Debug)]
pub(super) struct Enter {
    pub(super) entering: Entering,
    /// The memory for the document, if they get that.
    pub(super) room: Option<Load>,
    /// To make a large document. It is over when this is done.
    pub(super) turn: Option<Turn>,
}

/// A frame that came in, with the memory that it takes.
#[derive(Debug)]
pub(super) struct Taken {
    pub(super) frame: Bytes,
    /// What the document takes more after it. `None` for what is no update.
    pub(super) weight: Option<UpdateWeight>,
    /// It counts here until the room has it.
    pub(super) loads: Vec<Load>,
}

/// What others say to a room.
#[derive(Debug)]
pub(super) enum ToRoom {
    /// Whoever sends this has said before that they leave with their seat.
    Reserve {
        reserve: Reserve,
        outbox: Box<Outbox>,
    },
    Enter(Box<Enter>),
    Frame {
        peer: PeerId,
        /// What this person may do now, whatever the room was told before.
        level: AccessLevel,
        taken: Taken,
    },
    Level {
        peer: PeerId,
        level: AccessLevel,
    },
    Leave(PeerId),
    Edit {
        plan: Plan,
        author: UserId,
        /// The same as for a frame.
        loads: Vec<Load>,
        reply: oneshot::Sender<Result<BodyPoint, EditRefused>>,
    },
    /// Somebody changes the whole page, and for a moment what everybody else sends waits.
    Alone(Alone),
    /// The text between two places that the mark of a comment thread would lie on.
    Words {
        range: TextRange,
        reply: oneshot::Sender<Result<Vec<String>, EditRefused>>,
    },
    /// Where the words are that somebody has quoted for a comment.
    Quoted {
        quote: QuotedWords,
        /// What the pages and people in the text are called for whoever asks.
        names: Names,
        reply: oneshot::Sender<Result<TextRange, QuoteRefused>>,
    },
    /// How far the document is, if it is exactly at this entry.
    HowFar {
        point: BodyPoint,
        /// What the document takes then.
        weight: usize,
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

/// Until this is dropped, whoever looks for memory is told that the room's is on its way.
struct Memory {
    rooms: Arc<Rooms>,
    handle: Arc<Handle>,
}

impl Drop for Memory {
    fn drop(&mut self) {
        self.rooms.registry.is_free(&self.handle);
    }
}

pub(super) async fn run(rooms: Arc<Rooms>, handle: Arc<Handle>, letters: Letters) {
    // Before everything else, so that it goes last.
    let _memory = Memory {
        rooms: Arc::clone(&rooms),
        handle: Arc::clone(&handle),
    };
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
    let mut live = Live::new(Arc::clone(&rooms), Arc::clone(&handle), opened);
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
    let (room, footprint) = live.into_memory();
    free(&rooms, &handle, room).await;
    drop(footprint);
}

/// A large document consists of a hundred thousand things, each of which is given back by itself.
async fn free(rooms: &Rooms, handle: &Handle, room: Option<Box<Room<OctoEngine>>>) {
    if handle.bytes() <= SMALL {
        return;
    }
    if let Err(panic) = rooms.cpu.run(Lane::Interactive, move || drop(room)).await {
        let page = handle.body.page_id().0;
        tracing::error!(error = ?anyhow::Error::from(panic), ?page, "leaving a page has a fault");
    }
}
