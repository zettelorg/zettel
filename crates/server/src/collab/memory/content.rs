//! The memory for what requests do with pages beside the rooms.

use std::time::Duration;

use tokio::time::timeout;
use zettel_api::{UserId, WorkspaceId};

use super::jobs::{Job, Jobs};
use super::ledger::{Load, Payer};
use crate::collab::Collab;

/// Up to this much, something is on its way like what clients send and get. That is a page of some thousand blocks.
/// So whoever reads a short page does not wait for jobs with large ones.
const SMALL: usize = 8 << 20;

/// Memory that counts for a request, until it is dropped.
#[derive(Debug)]
pub(crate) struct ForContent(Kind);

#[derive(Debug)]
enum Kind {
    OnItsWay(Load),
    Job(Job),
}

impl ForContent {
    /// Whether it is enough for this too.
    pub(crate) fn covers(&self, bytes: usize) -> bool {
        match &self.0 {
            Kind::OnItsWay(load) => bytes <= load.amount(),
            Kind::Job(job) => job.has(bytes),
        }
    }
}

/// What there is on this server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Room {
    /// The most that one document may weigh.
    pub(crate) page: usize,
    /// What there is for all large things together.
    pub(crate) all: usize,
}

impl Collab {
    /// `None` for a server that keeps no rooms, which counts nothing.
    pub(crate) fn room_for_content(&self) -> Option<Room> {
        let pools = &self.rooms.as_ref()?.pools;
        Some(Room {
            page: pools.most_of_page(),
            all: pools.jobs.size(),
        })
    }

    /// The memory that all jobs share. `None` for a server that counts nothing.
    pub(crate) fn jobs(&self) -> Option<Jobs> {
        Some(self.rooms.as_ref()?.pools.jobs.clone())
    }

    /// Whether so much is large. One account does one such thing at a time.
    pub(crate) fn is_large(bytes: usize) -> bool {
        bytes > SMALL
    }

    /// Waits for so much. Without an account it is for a visitor, of whom only a few get here at a time. If something
    /// large takes more than there is, it gets all of it and goes alone. `None`: it took too long, or nothing is
    /// counted here, as [`Collab::room_for_content`] says.
    pub(crate) async fn claim_for_content(
        &self,
        (workspace, account): (WorkspaceId, Option<UserId>),
        bytes: usize,
        patience: Duration,
    ) -> Option<ForContent> {
        let rooms = self.rooms.as_ref()?;
        if Self::is_large(bytes) {
            let job = timeout(patience, rooms.pools.jobs.claim_bytes(bytes)).await;
            return job.ok().map(|job| ForContent(Kind::Job(job)));
        }
        let payer = Payer { workspace, account };
        let load = rooms.claim_moving(payer, bytes, patience).await;
        load.ok().map(|load| ForContent(Kind::OnItsWay(load)))
    }
}
