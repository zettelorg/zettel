//! What comes into a room and what comes out of it.

use std::fmt;
use std::sync::Arc;

use bytes::Bytes;
use zettel_api::{AccessLevel, BodyPoint, PresentPerson, StorageState, UserId};
use zettel_doc::engine::{ClientId, Config, Edit, Fault, LoadError, MessageLimits, Tree};

use super::settling::{SettleNews, SettleWish, SettledSoFar};
use crate::batch::{BatchOutcome, BodyId, Brings, EditTicket, PeerId, Receipt};
use crate::catch_up::History;
use crate::close::CloseReason;
use crate::document::StoredBody;
use crate::note::Note;
use crate::policy::Policy;
use crate::position::{LogEntry, LogSeq, WriterEpoch};
use crate::update::StateVector;

/// What every room of a server runs with.
#[derive(Debug, Clone)]
pub struct Settings {
    pub policy: Policy,
    pub document: Config,
    pub messages: MessageLimits,
}

/// A page as it was read from the database, in one transaction.
#[derive(Debug, Clone)]
pub struct OpenBody {
    pub body: BodyId,
    pub content: StoredBody,
    /// The last entry, in the log or in the snapshot.
    pub last: LogEntry,
    /// This start of the server, which writes what comes now.
    pub writer: WriterEpoch,
    pub settled: SettledSoFar,
    /// Text that was deleted unseen and not put back before the server stopped.
    pub notes: Vec<Note>,
}

/// Somebody has the page open and wants to join.
#[derive(Debug, Clone)]
pub struct Reserve {
    pub peer: PeerId,
    /// The id it writes under.
    pub client: ClientId,
    pub person: PresentPerson,
    /// Whose the id is in the database.
    pub stored_owner: Option<UserId>,
}

/// Somebody with a place was checked, and may see the page.
#[derive(Debug, Clone)]
pub struct Entering {
    pub peer: PeerId,
    pub level: AccessLevel,
    pub have: Have,
}

/// What a socket that enters has already.
#[derive(Debug, Clone)]
pub enum Have {
    /// The socket's task has sent it the log up to here, or it knew it.
    Through(BodyPoint),
    /// Its place in the log is not known: it gets the document.
    Document {
        state_vector: StateVector,
        history: History,
    },
}

/// What an account may do at the moment, by its budgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Allowance {
    Everything,
    /// It has used up its new client ids on this page: only those that have written before may write.
    KnownClients,
    /// The page has taken all the memory that one page may have, and this account sends something that makes it
    /// larger. To be said before each such update, and taken back after it: what deletes is still taken.
    Full,
    /// It has caused too many faults: it can read.
    Reading,
}

type PlanFn = Box<dyn FnOnce(&Tree, Option<BodyPoint>) -> Result<Vec<Edit>, EditRefused> + Send>;

/// Makes the edits from the content at that moment, or refuses to.
///
/// It is also told which stored version that content is. `None` means that there are edits in it
/// which are not stored yet, so it is no version that anybody can have seen: somebody who expects a
/// certain version has to be refused then too.
pub struct Plan {
    pub(super) make: PlanFn,
    pub(super) bytes: usize,
    pub(super) receipt: Option<Arc<Receipt>>,
    pub(super) signed: Signed,
    pub(super) brings: Brings,
}

/// In whose name the rows of a plan are stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Signed {
    /// Whoever asked for it has edited the page.
    ByWhoAsked,
    /// Nobody has edited the page by it: the rows are the server's own.
    ByTheServer,
}

impl Plan {
    /// `bytes` is what the plan has with it on the heap: the texts that it writes, mostly. While the page
    /// is being loaded the plan waits, and that counts against its author.
    #[must_use]
    pub fn new(
        bytes: usize,
        plan: impl FnOnce(&Tree, Option<BodyPoint>) -> Result<Vec<Edit>, EditRefused> + Send + 'static,
    ) -> Self {
        Self {
            bytes: bytes + size_of_val(&plan),
            make: Box::new(plan),
            receipt: None,
            signed: Signed::ByWhoAsked,
            brings: Brings::New,
        }
    }

    /// The same edits in the server's own name, for a change that is no edit of the text, such as the mark of
    /// a comment. Their rows have no author and are made through nothing, so nobody has edited the page by
    /// them. They still wait at the cost of whoever asked, and an account that may only read is refused
    /// with [`EditRefused::Busy`].
    #[must_use]
    pub fn as_server(self) -> Self {
        Self {
            signed: Signed::ByTheServer,
            ..self
        }
    }

    /// The same edits, of what was on the page before and comes back.
    #[must_use]
    pub(crate) fn of_before(self) -> Self {
        Self {
            brings: Brings::Back,
            ..self
        }
    }

    /// The same edits, with something that is stored together with them. If they change nothing, nothing is.
    #[must_use]
    pub fn with(self, receipt: Arc<Receipt>) -> Self {
        Self {
            receipt: Some(receipt),
            ..self
        }
    }

    /// The same edits, if `read` is still the last version and nothing waits to be stored. Then whoever has read that
    /// version knows all that is there. For any other version it is [`EditRefused::Changed`].
    #[must_use]
    pub fn only_on(self, read: BodyPoint) -> Self {
        let make = self.make;
        let make = move |tree: &Tree, now| match now == Some(read) {
            true => make(tree, now),
            false => Err(EditRefused::Changed),
        };
        Self {
            bytes: self.bytes + size_of_val(&make),
            make: Box::new(make),
            ..self
        }
    }

    /// The memory that it takes until it is made.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.bytes
    }
}

impl fmt::Debug for Plan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Plan({} bytes)", self.bytes)
    }
}

/// How starting over with a new document ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartOverResult {
    /// The new document is stored.
    Done,
    /// It is not, and the page stays as it is. It may be tried again later.
    NotNow,
    /// The content cannot be made into a new document.
    Impossible,
}

/// Everything that can happen to a room.
#[derive(Debug)]
pub enum Input {
    /// Keeps the room open and claims the client id. Nothing is sent yet: what somebody may see is
    /// checked after this, so that no change of access gets lost in between.
    Reserve(Reserve),
    Enter(Entering),
    Frame {
        peer: PeerId,
        frame: Bytes,
    },
    /// What somebody may do has changed. While they join, this only takes away: a right that was given
    /// meanwhile has to be said again after [`Input::Enter`].
    Level {
        peer: PeerId,
        level: AccessLevel,
    },
    /// The socket is closed.
    Leave(PeerId),
    /// What an account may do has changed. Its sockets that take nothing any more are closed when they
    /// could go on, so that their browsers join again.
    Allow {
        account: UserId,
        allowance: Allowance,
    },
    Saved(BatchOutcome),
    /// A change by the server. All its edits are made and stored, or none. It is refused with
    /// [`EditRefused::Busy`] when too much waits because of its author already.
    ///
    /// `author` is the account that asked for it, and what waits counts against that account in any
    /// case. Its rows are stored as edits of that account, unless the plan is one
    /// [`as_server`](Plan::as_server).
    Edit {
        plan: Plan,
        author: UserId,
        ticket: EditTicket,
    },
    /// Answers [`Output::Reload`]. `client` is a new id for the server's own edits.
    Reloaded {
        body: OpenBody,
        client: ClientId,
    },
    /// Answers [`Output::Settle`], with the wish that it is about.
    Settled(SettleWish, SettleNews),
    /// Answers [`Output::StartOver`].
    StartedOver(StartOverResult),
    /// Whether the server can store anything at all.
    Storage(StorageState),
    /// The time of [`Room::next_deadline`](super::Room::next_deadline) has come.
    Deadline,
    /// The server is stopping: take nothing new, save what there is, tell everybody, and close.
    Stop,
    /// Close now, whatever is not saved. Its authors still have it.
    End(CloseReason),
}

impl Input {
    /// Whether it can be handled while the document is away.
    pub(super) fn needs_no_document(&self) -> bool {
        match self {
            Self::Allow { .. }
            | Self::Reloaded { .. }
            | Self::Storage(_)
            | Self::Deadline
            | Self::End(_) => true,
            // Only after these is it certain what has to be in the document that is loaded, and in
            // which order.
            Self::Saved(_)
            | Self::Reserve(_)
            | Self::Enter(_)
            | Self::Frame { .. }
            | Self::Level { .. }
            | Self::Leave(_)
            | Self::Edit { .. }
            | Self::Settled(..)
            | Self::StartedOver(_)
            | Self::Stop => false,
        }
    }
}

/// Why a page needs a new document. The third reason, damage, is a person's decision about a page
/// that cannot be opened, so it never comes from a room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartOverReason {
    /// No snapshot can be made, so the log would grow for good.
    NoSnapshot,
    /// Too many client ids have written in it.
    ManyClients,
}

/// Why the document is not used any more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReloadReason {
    /// It is broken.
    Fault(Fault),
    /// It has part of a change that was then refused. That is nobody's fault.
    Undo,
    /// It is not what the log says, see [`SettleNews::Diverged`].
    Diverged,
    /// Other entries have the numbers of a batch.
    Conflict,
    /// Somebody who joins has read entries that this room does not know of.
    Passed,
    /// The batch that was out has ended, with an entry that did not fit before.
    Late,
    /// An entry that waited in the save slot no longer fits. It was left out.
    LeftOut(LogSeq),
}

/// Why a change by the server was not made. The page is as if it had never been asked for.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EditRefused {
    #[error("the page cannot take the edit: {0}")]
    Refused(zettel_doc::engine::EditRefusal),
    /// The page would have more blocks than it may, and more than it has.
    #[error("the page would have more than {max} blocks")]
    TooManyBlocks { max: usize },
    /// It is not the version that was to be changed.
    #[error("the page has changed")]
    Changed,
    /// Trying again helps.
    #[error("the page is busy")]
    Busy,
    #[error("the page was closed before the edit was stored")]
    Ended(CloseReason),
}

/// Everything a room asks for.
#[derive(Debug)]
pub enum Output {
    Send {
        to: Vec<PeerId>,
        frame: Bytes,
    },
    /// The room has forgotten this peer already.
    Close {
        peer: PeerId,
        why: CloseReason,
    },
    /// Entries are missing between what this socket has and what the room still holds: send it the
    /// log from the table, and let it enter again.
    JoinGap(PeerId),
    /// The save slot has a batch to take. Also right after a save that failed: the room does not know
    /// how long to wait before the next try.
    Ready,
    /// This account has far more unsaved than anybody types. Read nothing more from its sockets on this
    /// page, new ones included, until [`Output::ReadAgain`]. What was read already is still taken. A
    /// socket that is not read cannot answer pings either.
    StopReading(UserId),
    ReadAgain(UserId),
    /// A batch was handed out and has not ended in a long time. It can be taken again, and nothing is
    /// lost, but whoever took it has a fault.
    SaveLost,
    /// To be answered with [`Input::Settled`], also when it failed.
    Settle(SettleWish),
    /// The first update under a client id that was not known. It counts against the account.
    NewClient(UserId),
    /// The account sent an update that broke the document, or deleted more unseen than anybody may. It is
    /// never about something that others have done.
    Strike(UserId),
    /// The account sent an update that brought nothing new, or one because of which so many bytes of the
    /// page or of lost text had to be read again. The update itself is small, and costs time all the same.
    /// The room bounds both on its page, and the account's budget has to do it for all of them.
    Repeated {
        account: UserId,
        bytes: usize,
    },
    /// The account deleted text without having seen it, and this many bytes were put back. Not for what
    /// somebody types where another has deleted.
    PutBack {
        account: UserId,
        bytes: usize,
    },
    Answer {
        ticket: EditTicket,
        result: Result<BodyPoint, EditRefused>,
    },
    /// Read the page from the database again, and give it back with [`Input::Reloaded`]. The room
    /// waits, and its peers stay.
    Reload(ReloadReason),
    /// The stored page cannot be read. The room is over.
    Unreadable(LoadError),
    /// Give the page a new document, made from exactly this state, and answer with
    /// [`Input::StartedOver`]. Everything is stored and confirmed, and nothing new is taken.
    StartOver {
        reason: StartOverReason,
        from: BodyPoint,
    },
    /// Nobody is here and nothing is left to do. If somebody comes at this very moment, keep the room:
    /// it says so again later.
    Evict,
    /// The room has ended, for this reason, and is of no use any more. Whoever comes needs a new one.
    Over(CloseReason),
}
