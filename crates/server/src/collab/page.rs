//! A page that a request has open, to change it as the server does.

use tokio::sync::oneshot;
use zettel_api::{BodyPoint, UserId};
use zettel_collab::{CloseReason, EditRefused, Plan};
use zettel_db::body::BodyRef;

use super::budgets::Budgets;
use super::registry::Seat;
use super::room::ToRoom;
use super::{Collab, now};

/// The room of a page, which stays open while somebody has this. So nothing has to be loaded any more between
/// the last look at whether they may do something and the change itself.
#[derive(Debug)]
pub(crate) struct OpenPage {
    seat: Seat,
    author: UserId,
}

impl Collab {
    /// Opens the room of a page for a request of `author`, who may edit it, and waits until it is there.
    ///
    /// # Errors
    ///
    /// [`EditRefused::Ended`] with the reason why there is no room.
    pub(crate) async fn open(
        &self,
        body: BodyRef,
        author: UserId,
    ) -> Result<OpenPage, EditRefused> {
        let Some(rooms) = &self.rooms else {
            return Err(EditRefused::Ended(CloseReason::Restarting));
        };
        let seat = rooms.seat(body, Some(author)).map_err(EditRefused::Ended)?;
        seat.opened().await.map_err(EditRefused::Ended)?;
        Ok(OpenPage { seat, author })
    }
}

impl OpenPage {
    /// Changes the page. The answer is the version with that change, once it is stored: its last entry is the
    /// change itself, whoever has written something right after it.
    ///
    /// `bytes` is about how much of it is new. It counts against what the author may add to all pages in an
    /// hour, as what they type does. The plan says by itself how much memory it takes while it waits.
    ///
    /// # Errors
    ///
    /// See [`EditRefused`]. The page is then as if nobody had asked, unless the plan was made and the room
    /// ended after that.
    pub(crate) async fn edit(&self, bytes: usize, plan: Plan) -> Result<BodyPoint, EditRefused> {
        let kib = u32::try_from(bytes.div_ceil(1 << 10)).unwrap_or(u32::MAX);
        if !self.budgets().log(self.author, kib, now()) {
            return Err(EditRefused::Busy);
        }
        let (reply, answer) = oneshot::channel();
        let edit = ToRoom::Edit {
            plan,
            author: self.author,
            reply,
        };
        self.seat.send(edit).await.map_err(EditRefused::Ended)?;
        let answer = answer.await;
        answer.unwrap_or_else(|_gone| Err(EditRefused::Ended(self.seat.end())))
    }

    fn budgets(&self) -> &Budgets {
        self.seat.budgets()
    }
}
