//! A page that a request has open, to change it as the server does.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{mpsc, oneshot};
use zettel_api::{BodyPoint, QuotedWords, UserId};
use zettel_collab::{CloseReason, EditRefused, Plan, QuoteRefused};
use zettel_db::body::BodyRef;
use zettel_doc::engine::TextRange;
use zettel_doc::markdown::Names;

use super::memory::{FOR_SAVES, Load, Payer, Purpose};
use super::registry::Seat;
use super::room::{Alone, TimeAlone, ToRoom};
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
        let memory = self.memory_for(plan.bytes()).await?;
        self.edit_with(plan, Way::Passing(memory)).await
    }

    /// Waits for the memory of a change with so many bytes ([`Plan::bytes`]). Get it before anything that others wait for.
    ///
    /// # Errors
    ///
    /// [`EditRefused::Busy`] if that takes too long.
    pub(crate) async fn memory_for(&self, bytes: usize) -> Result<ChangeMemory, EditRefused> {
        let rooms = self.seat.rooms();
        let payer = Payer {
            workspace: self.seat.workspace(),
            account: Some(self.author),
        };
        let on_its_way = rooms.claim_moving(payer, bytes, FOR_SAVES).await;
        // If that is more than a page may have, the room refuses it.
        let weight = (bytes * USUALLY).min(rooms.pools.most_of_page());
        let in_page = rooms.claim(payer, Purpose::Write, weight).await;
        let (Ok(on_its_way), Ok(in_page)) = (on_its_way, in_page) else {
            return Err(EditRefused::Busy);
        };
        let loads = vec![on_its_way, in_page];
        Ok(ChangeMemory { bytes, loads })
    }

    /// Has the page for the author alone, for a moment: what is typed on it waits, and comes after the change that
    /// they make in [this way](Way::Alone). When this is answered, everything that was typed before is stored. The memory
    /// for the change comes first: nobody waits for any with the page in hand. `time` is what the request has for all its
    /// tries.
    ///
    /// # Errors
    ///
    /// As for [`edit`](Self::edit). [`EditRefused::Changed`] if the time was over before that, and others go on.
    pub(crate) async fn alone(
        &self,
        memory: ChangeMemory,
        time: &TimeAlone,
    ) -> Result<AlonePage, EditRefused> {
        if time.is_over() {
            return Err(EditRefused::Busy);
        }
        let (letters, alone) = Alone::new(time.clone());
        let begins = self.seat.send(ToRoom::Alone(alone)).await;
        begins.map_err(EditRefused::Ended)?;
        let nothing = Plan::append(Vec::new(), |_planned| {});
        let answer = self.send_alone(&letters, nothing, Vec::new()).await?;
        self.answered(answer).await?;
        Ok(AlonePage { letters, memory })
    }

    /// Changes the page with memory that is there already, so it waits for none. [`EditRefused::Changed`] also for whoever
    /// has had the page alone for too long, and others go on.
    ///
    /// # Errors
    ///
    /// As for [`edit`](Self::edit), and [`EditRefused::Busy`] if the memory is for less.
    pub(crate) async fn edit_with(&self, plan: Plan, way: Way) -> Result<BodyPoint, EditRefused> {
        if !way.memory().covers(plan.bytes()) {
            return Err(EditRefused::Busy);
        }
        let answer = match way {
            Way::Passing(ChangeMemory { loads, .. }) => {
                let (edit, answer) = self.change(plan, loads);
                self.seat.send(edit).await.map_err(EditRefused::Ended)?;
                answer
            }
            // Everybody goes on as soon as the room has taken it.
            Way::Alone(AlonePage { letters, memory }) => {
                self.send_alone(&letters, plan, memory.loads).await?
            }
        };
        self.answered(answer).await
    }

    fn change(&self, plan: Plan, loads: Vec<Load>) -> (ToRoom, Answer) {
        let (reply, answer) = oneshot::channel();
        let edit = ToRoom::Edit {
            plan,
            author: self.author,
            loads,
            reply,
        };
        (edit, answer)
    }

    async fn send_alone(
        &self,
        letters: &mpsc::Sender<ToRoom>,
        plan: Plan,
        loads: Vec<Load>,
    ) -> Result<Answer, EditRefused> {
        let (edit, answer) = self.change(plan, loads);
        let sent = letters.send(edit).await;
        sent.map_err(|_over| {
            let ended = self.seat.has_ended();
            ended.map_or(EditRefused::Changed, EditRefused::Ended)
        })?;
        Ok(answer)
    }

    async fn answered(&self, answer: Answer) -> Result<BodyPoint, EditRefused> {
        let answer = answer.await;
        answer.unwrap_or_else(|_gone| Err(EditRefused::Ended(self.seat.end())))
    }
}

/// What a room says about a change.
type Answer = oneshot::Receiver<Result<BodyPoint, EditRefused>>;

/// The memory for a change of so many bytes, until the room has it.
#[derive(Debug)]
pub(crate) struct ChangeMemory {
    bytes: usize,
    loads: Vec<Load>,
}

impl ChangeMemory {
    pub(crate) fn covers(&self, bytes: usize) -> bool {
        bytes <= self.bytes
    }
}

/// How a change comes to the room. Its memory is there in either way.
#[derive(Debug)]
pub(crate) enum Way {
    /// In line with what others do.
    Passing(ChangeMemory),
    /// While the others wait.
    Alone(AlonePage),
}

impl Way {
    fn memory(&self) -> &ChangeMemory {
        match self {
            Self::Passing(memory) | Self::Alone(AlonePage { memory, .. }) => memory,
        }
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
    memory: ChangeMemory,
}

impl AlonePage {
    /// Whether the memory that came with it is enough for a change of so many bytes.
    pub(crate) fn covers(&self, bytes: usize) -> bool {
        self.memory.covers(bytes)
    }
}
