//! Whether there is a place for one more socket.

use std::time::Duration;

use tokio::time::sleep;
use zettel_api::PageId;
use zettel_collab::CloseReason;

use crate::collab::budgets::{Counted, NoPlace, Place};
use crate::collab::memory::Payer;
use crate::collab::{Rooms, now};
use crate::http::Share;

/// How long somebody waits for the place of a socket that is told to go.
const PATIENCE: Duration = Duration::from_secs(1);
const LOOK_AGAIN: Duration = Duration::from_millis(20);

/// Whether there is a place for a socket.
#[derive(Debug)]
pub(super) enum Admission {
    Place(Place),
    /// No, and the client can be told so on the socket.
    Full(CloseReason, Share<Counted>),
    /// Not even that.
    Crowded,
}

impl Rooms {
    /// A place for a socket. If all are taken, whoever has more than twice as many as this account loses one, so
    /// that a few accounts cannot keep everybody else out.
    pub(super) async fn admit(&self, payer: Payer, page: PageId) -> Admission {
        let until = now() + PATIENCE;
        let why = loop {
            match self.budgets.place(payer, page) {
                Ok(place) => return Admission::Place(place),
                Err(NoPlace::OfAccount) => break CloseReason::TooMuchOpen,
                Err(NoPlace::OnPage) => break CloseReason::Busy,
                Err(NoPlace::Anywhere) if now() < until && self.watchers.cut_back(payer) => {
                    sleep(LOOK_AGAIN).await;
                }
                Err(NoPlace::Anywhere) => break CloseReason::Busy,
            }
        };
        let refusal = self.budgets.refusal(payer);
        refusal.map_or(Admission::Crowded, |place| Admission::Full(why, place))
    }
}
