//! What a client has sent, on its way to the room, with the memory that it takes.

use axum::body::Bytes;
use zettel_collab::frames::{ClientFrame, is_cursor};
use zettel_collab::{CloseReason, PeerId};
use zettel_doc::engine::{UpdateWeight, weigh_update};

use crate::Lane;
use crate::collab::memory::{FOR_SAVES, Payer, Purpose};
use crate::collab::room::ToRoom;
use crate::collab::{Rooms, weigh};

impl Rooms {
    /// Claims the memory for a frame until it is saved, and for what the page takes more after it. Whoever sends
    /// more than there is room for waits here for a moment.
    pub(in crate::collab) async fn take_in(
        &self,
        payer: Payer,
        peer: PeerId,
        frame: Bytes,
    ) -> Result<ToRoom, CloseReason> {
        let on_its_way = self.claim_moving(payer, frame.len(), FOR_SAVES).await;
        // It is about what is not saved, and not about what is open.
        let mut loads = vec![on_its_way.map_err(|_shortage| CloseReason::Busy)?];
        let (frame, weight) = self.weigh_frame(frame).await?;
        if let Some(weight) = weight {
            // If that is more than a page may have, the room refuses the update, and says so.
            let bytes = weight.bytes.min(self.pools.most_of_page());
            loads.push(self.claim(payer, Purpose::Write, bytes).await?);
        }
        Ok(ToRoom::Frame {
            peer,
            frame,
            weight,
            loads,
        })
    }

    /// `None` for what adds nothing to the page. What is wrong with a frame, the room says.
    async fn weigh_frame(
        &self,
        frame: Bytes,
    ) -> Result<(Bytes, Option<UpdateWeight>), CloseReason> {
        if is_cursor(&frame) {
            return Ok((frame, None));
        }
        let limits = self.settings.messages.clone();
        let of = move |frame: &Bytes| match ClientFrame::decode(frame, &limits) {
            Ok(ClientFrame::Update(update)) => weigh_update(update.as_bytes()),
            Ok(ClientFrame::Join(_) | ClientFrame::Rescue(_) | ClientFrame::Awareness(_))
            | Err(_) => None,
        };
        let bytes = frame.len();
        let weighed = weigh(&self.cpu, Lane::Interactive, frame, bytes, of).await;
        weighed.map_err(|panic| {
            tracing::error!(error = ?anyhow::Error::from(panic), "weighing an update has a fault");
            CloseReason::Invalid
        })
    }
}
