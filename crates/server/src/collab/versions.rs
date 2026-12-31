//! Who may keep a version of a page, and take one back.
//!
//! Somebody who replaces the text of a page keeps the version before it first, and takes it back if the text was not
//! replaced after all. A version that is kept in between rests on that one: it names only those who have written since, or
//! is not made at all, because there is one of the same text. So versions of one page are kept one after the other, by
//! whoever has the [`VersionTurn`]: the store takes nothing else.

use tokio::sync::OwnedSemaphorePermit;
use zettel_api::PageId;
use zettel_db::body::BodyRef;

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
    /// Waits for it. Whoever has it waits for no memory, so have all that you need first.
    pub(super) async fn of(&self, body: BodyRef) -> VersionTurn {
        let lane = self.0.lane(body.page_id(), 1);
        VersionTurn {
            body,
            // An error would only mean that nobody has to wait: nobody closes a lane.
            _permit: lane.acquire_owned().await.ok(),
        }
    }

    /// The turn, if nobody has it now. For work in the background, which has memory and a place in hand that others wait
    /// for: it waits for nobody, and is done again later.
    pub(super) fn free(&self, body: BodyRef) -> Option<VersionTurn> {
        let lane = self.0.lane(body.page_id(), 1);
        let permit = lane.try_acquire_owned().ok()?;
        Some(VersionTurn {
            body,
            _permit: Some(permit),
        })
    }
}
