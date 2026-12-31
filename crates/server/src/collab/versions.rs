//! Who may keep a version of a page, and take one back.
//!
//! Somebody who replaces the text of a page keeps the version before it first, and takes it back if the text was not
//! replaced after all. A version that is kept in between rests on that one: it names only those who have written since, or
//! is not made at all, because there is one of the same text. So versions of one page are kept one after the other, by
//! whoever has the [`VersionTurn`]: the store takes nothing else.

use tokio::sync::OwnedSemaphorePermit;
use zettel_api::PageId;
use zettel_db::DbError;
use zettel_db::body::{BodyRef, NewRevision};

use super::Rooms;
use crate::http::turns::Lanes;

/// The right to keep versions of one page and to take them back, until it is dropped.
#[derive(Debug)]
pub struct VersionTurn {
    body: BodyRef,
    /// `None` only if nobody has to wait for anybody any more.
    _permit: Option<OwnedSemaphorePermit>,
}

impl VersionTurn {
    /// The page that it is for.
    #[must_use]
    pub fn body(&self) -> BodyRef {
        self.body
    }
}

/// Where everybody waits for the turn of a page.
#[derive(Debug, Default)]
pub(super) struct VersionTurns(Lanes<PageId>);

impl VersionTurns {
    pub(super) async fn of(&self, body: BodyRef) -> VersionTurn {
        let lane = self.0.lane(body.page_id(), 1);
        VersionTurn {
            body,
            // An error would only mean that nobody has to wait: nobody closes a lane.
            _permit: lane.acquire_owned().await.ok(),
        }
    }
}

impl Rooms {
    /// Keeps a version of a page that nobody waits for, or that a new document rests on, when it is its turn.
    pub(super) async fn keep_version(
        &self,
        body: BodyRef,
        revision: NewRevision,
    ) -> Result<(), DbError> {
        let turn = self.versions.of(body).await;
        self.store.capture_revision(&turn, revision).await.map(drop)
    }
}
