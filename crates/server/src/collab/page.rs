//! A page that a request has open, to change it as the server does.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{mpsc, oneshot};
use zettel_api::{BodyPoint, QuotedWords, UserId};
use zettel_collab::{CloseReason, EditRefused, Plan, QuoteRefused};
use zettel_db::body::BodyRef;
use zettel_doc::engine::TextRange;
use zettel_doc::markdown::Names;

use super::memory::{FOR_SAVES, Payer, Purpose};
use super::registry::Seat;
use super::room::{Alone, ToRoom};
use super::{Collab, Rooms, USUALLY, now};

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
        rooms.open_page(body, author).await
    }

    /// Counts about so many bytes that are stored because of `author` without a room, on pages that are new. See
    /// [`OpenPage::spend`].
    ///
    /// # Errors
    ///
    /// How long it takes until there is room for so much again.
    pub(crate) fn spend(&self, author: UserId, bytes: usize) -> Result<(), Duration> {
        let rooms = self.rooms.as_ref();
        rooms.map_or(Ok(()), |rooms| rooms.budgets.store(author, bytes, now()))
    }

    /// Gives back what [`spend`](Self::spend) counted, because it is certain that nothing was stored.
    pub(crate) fn give_back(&self, author: UserId, bytes: usize) {
        if let Some(rooms) = self.rooms.as_ref() {
            rooms.budgets.store_nothing(author, bytes);
        }
    }
}

impl Rooms {
    /// See [`Collab::open`].
    pub(super) async fn open_page(
        self: &Arc<Self>,
        body: BodyRef,
        author: UserId,
    ) -> Result<OpenPage, EditRefused> {
        let ended = |why| EditRefused::Ended(self.as_told_to(Some(author), body, why));
        let seat = self.seat(body, Some(author)).map_err(ended)?;
        seat.opened().await.map_err(ended)?;
        Ok(OpenPage { seat, author })
    }
}

impl OpenPage {
    /// The text between two places that the mark of a comment thread would lie on, piece by piece, as the
    /// page is at this moment. Nothing changes by asking.
    ///
    /// # Errors
    ///
    /// As [`Plan::mark`] is refused for its two places, and [`EditRefused::Ended`] for a room that is gone.
    pub(crate) async fn words(&self, range: TextRange) -> Result<Vec<String>, EditRefused> {
        let (reply, answer) = oneshot::channel();
        let question = ToRoom::Words { range, reply };
        self.seat.send(question).await.map_err(EditRefused::Ended)?;
        let answer = answer.await;
        answer.unwrap_or_else(|_gone| Err(EditRefused::Ended(self.seat.end())))
    }

    /// The range whose text says `quote`, as the page is at this moment. `names` are those that whoever asks can see.
    /// Nothing changes by asking.
    ///
    /// # Errors
    ///
    /// Why the words are not one place of the page, or as for [`words`](Self::words).
    pub(crate) async fn quoted(
        &self,
        quote: QuotedWords,
        names: Names,
    ) -> Result<TextRange, QuoteRefused> {
        let (reply, answer) = oneshot::channel();
        let question = ToRoom::Quoted {
            quote,
            names,
            reply,
        };
        self.seat.send(question).await.map_err(EditRefused::Ended)?;
        let answer = answer.await;
        answer.unwrap_or_else(|_gone| Err(EditRefused::Ended(self.seat.end()).into()))
    }

    /// Counts about so many bytes that are stored because of the author, in the log or beside it. What they type
    /// counts against the same. Ask before anything is stored.
    ///
    /// # Errors
    ///
    /// How long it takes until there is room for so much again.
    pub(crate) fn spend(&self, bytes: usize) -> Result<(), Duration> {
        self.seat.rooms().budgets.store(self.author, bytes, now())
    }

    /// Gives back what [`spend`](Self::spend) counted, because it is certain that nothing was stored.
    pub(crate) fn give_back(&self, bytes: usize) {
        let budgets = &self.seat.rooms().budgets;
        budgets.store_nothing(self.author, bytes);
    }

    /// Changes the page. The answer is the version with that change, once it is stored: its last entry is the
    /// change itself, whoever has written something right after it. The plan says by itself how much memory it
    /// takes while it waits.
    ///
    /// # Errors
    ///
    /// See [`EditRefused`]. The page is then as if nobody had asked, unless the plan was made and the room
    /// ended after that.
    pub(crate) async fn edit(&self, plan: Plan) -> Result<BodyPoint, EditRefused> {
        self.change(plan, None).await
    }

    /// Has the page for the author alone, for a moment: what is typed on it waits, and comes after the change that
    /// they make [with it](Self::edit_alone). When this is answered, everything that was typed before is stored.
    ///
    /// # Errors
    ///
    /// As for [`edit`](Self::edit).
    pub(crate) async fn alone(&self) -> Result<AlonePage, EditRefused> {
        let (letters, alone) = Alone::new();
        let begins = self.seat.send(ToRoom::Alone(alone)).await;
        begins.map_err(EditRefused::Ended)?;
        let alone = AlonePage { letters };
        let nothing = Plan::append(Vec::new(), |_planned| {});
        self.change(nothing, Some(&alone)).await?;
        Ok(alone)
    }

    /// The same as [`edit`](Self::edit) for whoever has the page alone. [`EditRefused::Changed`] if they have had it for too
    /// long, and others go on.
    pub(crate) async fn edit_alone(
        &self,
        plan: Plan,
        alone: &AlonePage,
    ) -> Result<BodyPoint, EditRefused> {
        self.change(plan, Some(alone)).await
    }

    async fn change(
        &self,
        plan: Plan,
        alone: Option<&AlonePage>,
    ) -> Result<BodyPoint, EditRefused> {
        let rooms = self.seat.rooms();
        let payer = Payer {
            workspace: self.seat.workspace(),
            account: Some(self.author),
        };
        let on_its_way = rooms.claim_moving(payer, plan.bytes(), FOR_SAVES).await;
        // If that is more than a page may have, the room refuses it.
        let bytes = (plan.bytes() * USUALLY).min(rooms.pools.most_of_page());
        let in_page = rooms.claim(payer, Purpose::Write, bytes).await;
        let (Ok(on_its_way), Ok(in_page)) = (on_its_way, in_page) else {
            return Err(EditRefused::Busy);
        };
        let (reply, answer) = oneshot::channel();
        let edit = ToRoom::Edit {
            plan,
            author: self.author,
            loads: vec![on_its_way, in_page],
            reply,
        };
        match alone {
            None => self.seat.send(edit).await.map_err(EditRefused::Ended)?,
            Some(AlonePage { letters }) => {
                let sent = letters.send(edit).await;
                sent.map_err(|_over| {
                    let ended = self.seat.has_ended();
                    ended.map_or(EditRefused::Changed, EditRefused::Ended)
                })?;
            }
        }
        let answer = answer.await;
        answer.unwrap_or_else(|_gone| Err(EditRefused::Ended(self.seat.end())))
    }
}

#[cfg(test)]
impl OpenPage {
    /// How much of what people do on the page waits for the room.
    pub(crate) fn waiting(&self) -> usize {
        self.seat.waiting()
    }
}

/// See [`OpenPage::alone`]. Everybody goes on when this is dropped.
#[derive(Debug)]
pub(crate) struct AlonePage {
    letters: mpsc::Sender<ToRoom>,
}
