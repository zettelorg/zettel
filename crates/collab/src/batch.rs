//! What is saved in one transaction, and how that ended.

use std::fmt::Debug;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use zettel_api::{
    ApiTokenId, AuditAction, AuditEntryId, FileId, PageId, ThreadId, TokenActivityId, TokenVia,
    UserId, WorkspaceId,
};
use zettel_doc::engine::ClientId;

use crate::close::CloseReason;
use crate::note::{NoteChange, NoteKey, NoteStep, NotesAfter};
use crate::position::{Generation, LogSeq};
use crate::update::{OriginalUpdate, StoredUpdate};

/// One connection. The server never gives out the same twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PeerId(pub u64);

/// An edit of the server itself that somebody waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EditTicket(pub u64);

/// Which document of which page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BodyId {
    pub workspace: WorkspaceId,
    pub page: PageId,
    pub generation: Generation,
}

/// An entry for the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub seq: LogSeq,
    pub update: OriginalUpdate,
    /// `None` is the server itself.
    pub author: Option<UserId>,
    /// `None` for somebody at a browser.
    pub through: Option<Through>,
    pub brings: Brings,
    pub(crate) origin: Origin,
}

/// Whether what an entry adds to the text is new there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Brings {
    /// Somebody writes it now.
    New,
    /// It was on the page before, in a version that comes back. Whoever is mentioned in it is not told of that.
    Back,
}

/// Where the bytes of a row come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Origin {
    /// Under which client id they add something.
    pub(crate) writer: ClientId,
    /// The socket that has it already.
    pub(crate) peer: Option<PeerId>,
}

/// Whose a client id is, from its first update on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientRow {
    pub client: ClientId,
    pub account: UserId,
}

/// How whoever asks for an edit has named it, so that it is made once however often it is asked for. The key and the
/// request are hashes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EditName {
    pub key: [u8; 32],
    pub account: UserId,
    pub request: [u8; 32],
}

/// The program that edits a page for somebody: how it came in, and with which of their tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Through {
    pub via: TokenVia,
    pub token: ApiTokenId,
}

/// A line for the log of the workspace: what was done with the page, and by whom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoggedEdit {
    pub entry: AuditEntryId,
    pub action: AuditAction,
    pub account: UserId,
}

/// That an edit puts the mark of a comment thread on words of the page. Only [`Plan::mark`](crate::Plan::mark)
/// makes one, for the plan that does exactly that. So whoever stores it with the rows of the edit knows that
/// those rows are the mark of this thread, and nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ThreadMark {
    thread: ThreadId,
}

impl ThreadMark {
    pub(crate) fn of(thread: ThreadId) -> Self {
        Self { thread }
    }

    /// The thread whose mark it is.
    #[must_use]
    pub fn thread(self) -> ThreadId {
        self.thread
    }
}

/// What is written down about an edit in the very transaction that stores it. So it is there exactly if the edit is,
/// whatever becomes of the server or of whoever asked.
#[derive(Debug, Default)]
pub struct Receipt {
    pub name: Option<EditName>,
    /// The line in what programs have done. It says "done" then.
    pub line: Option<TokenActivityId>,
    pub logged: Option<LoggedEdit>,
    /// What the edit is made through. It is stored with each of its rows.
    pub through: Option<Through>,
    /// Whoever asks for the same once more waits until this is dropped: then the edit is stored, or never will be.
    pub turn: Option<Box<dyn Debug + Send + Sync>>,
    /// What there is to see on the page only since this edit, if it is more than text.
    pub makes: Option<EditMakes>,
}

/// What an edit brings to its page. Whoever asks for the same edit a second time is told which one it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditMakes {
    /// The mark of a thread. It is stored with the rows of the edit, and an edit that marks nothing is refused, so it is
    /// there exactly if the mark is.
    Mark(ThreadMark),
    /// A block for a file that was stored before, for this edit.
    File(FileId),
}

impl Receipt {
    /// Whether it says anything that has to be written down.
    pub(crate) fn is_to_store(&self) -> bool {
        self.name.is_some() || self.line.is_some() || self.logged.is_some()
    }
}

/// What has to be saved together: an update with everything that follows from it, or all the edits
/// of one change by the server.
#[derive(Debug, Clone)]
pub(crate) struct Group {
    /// The number of its first row, or of the next one that comes if it has none.
    pub(crate) first: LogSeq,
    pub(crate) rows: Vec<Row>,
    pub(crate) client: Option<ClientRow>,
    pub(crate) notes: Vec<NoteStep>,
    pub(crate) ticket: Option<EditTicket>,
    pub(crate) receipt: Option<Arc<Receipt>>,
    /// Whose share of the slot it takes. `None` is the server.
    pub(crate) account: Option<UserId>,
    pub(crate) taken_at: Instant,
}

impl Group {
    /// What the transaction writes, texts of notes included.
    pub(crate) fn bytes(&self) -> usize {
        let rows = self.rows.iter().map(|row| row.update.as_bytes().len());
        rows.sum::<usize>() + self.notes.iter().map(NoteStep::bytes).sum::<usize>()
    }
}

/// What waits to be saved, and the memory that it takes: an update of one letter has some twenty bytes,
/// and needs twenty times as many here. The text of a note counts too.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Unsaved {
    pub rows: usize,
    pub bytes: usize,
}

impl Unsaved {
    pub(crate) const PER_ROW: usize = 400;

    /// One thing with so many bytes.
    pub(crate) fn of_one(bytes: usize) -> Self {
        Self {
            rows: 1,
            bytes: bytes + Self::PER_ROW,
        }
    }

    pub(crate) fn of(group: &Group) -> Self {
        let rows = group.rows.len();
        Self {
            rows,
            bytes: group.bytes() + rows * Self::PER_ROW,
        }
    }

    pub(crate) fn add(&mut self, other: Self) {
        self.rows += other.rows;
        self.bytes += other.bytes;
    }

    pub(crate) fn take(&mut self, other: Self) {
        self.rows -= other.rows;
        self.bytes -= other.bytes;
    }
}

/// What one transaction stores for one page. Its content never changes: when it is not known
/// whether it was stored, the same bytes go again under the same numbers.
#[derive(Debug)]
pub struct Batch {
    pub(crate) body: BodyId,
    /// The number of the first row. There can be none, and then only notes are settled.
    pub(crate) first: LogSeq,
    pub(crate) groups: Vec<Group>,
    pub(crate) after: NotesAfter,
    /// Made when somebody asks: that copies the texts.
    pub(crate) notes: OnceLock<Vec<NoteChange>>,
}

impl Batch {
    #[must_use]
    pub fn body(&self) -> BodyId {
        self.body
    }

    /// The number its first row has, or would have.
    #[must_use]
    pub fn first(&self) -> LogSeq {
        self.first
    }

    /// In the order of their numbers, without a gap.
    pub fn rows(&self) -> impl Iterator<Item = &Row> {
        self.groups.iter().flat_map(|group| &group.rows)
    }

    /// The client ids that write for the first time.
    pub fn clients(&self) -> impl Iterator<Item = ClientRow> {
        self.groups.iter().filter_map(|group| group.client)
    }

    /// What else is stored with the edits of the server, only if the rows of this batch are new, or it has none.
    pub fn receipts(&self) -> impl Iterator<Item = &Receipt> {
        self.groups
            .iter()
            .filter_map(|group| group.receipt.as_deref())
    }

    /// The marks of comment threads that this batch puts on, each with the entry that it is stored as: the last
    /// row of its edit. Like the receipts, only for rows that are new.
    pub fn marks(&self) -> impl Iterator<Item = (ThreadMark, LogSeq)> {
        self.groups.iter().filter_map(|group| {
            let mark = match group.receipt.as_deref()?.makes? {
                EditMakes::Mark(mark) => mark,
                EditMakes::File(_) => return None,
            };
            Some((mark, group.rows.last()?.seq))
        })
    }

    /// What becomes of each note that this batch changes, once and in the end, whatever happened to it
    /// on the way.
    ///
    /// **Write them only if the rows of this batch are new.** When the batch goes again and its rows are
    /// found in the log, its notes were written then too, and may have been changed since: writing them
    /// again would bring back text that its author has deleted.
    pub fn notes(&self) -> impl Iterator<Item = &NoteChange> {
        self.notes.get_or_init(|| self.after.write_out()).iter()
    }

    #[must_use]
    pub fn bytes(&self) -> usize {
        self.groups.iter().map(Group::bytes).sum::<usize>()
    }

    /// The memory that it takes.
    pub(crate) fn held(&self) -> usize {
        let groups = self.groups.iter().map(|group| Unsaved::of(group).bytes);
        groups.sum::<usize>() + self.after.bytes()
    }

    /// Says how saving this batch ended.
    #[must_use]
    pub fn ended(self: &Arc<Self>, result: SaveResult) -> BatchOutcome {
        BatchOutcome {
            batch: Arc::clone(self),
            result,
        }
    }
}

/// How saving one page ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SaveResult {
    /// **The commit was answered**, or exactly these rows were found in the log. Nothing else may be
    /// called this: people are told "Saved".
    Saved,
    /// Somebody else had the page locked.
    Locked,
    /// Nothing was stored. The room says [`Output::Ready`](crate::Output::Ready) at once, so whoever
    /// saves has to wait before trying again, longer each time.
    Failed,
    /// Nobody knows whether it was stored.
    Unclear,
    /// Other rows have these numbers.
    Conflict,
    /// The page is gone.
    Gone,
    /// The page has a new document.
    Replaced,
    /// The stored body cannot be read.
    Damaged,
}

/// How saving a batch ended. Only the batch itself makes one.
#[derive(Debug, Clone)]
pub struct BatchOutcome {
    pub(crate) batch: Arc<Batch>,
    pub(crate) result: SaveResult,
}

impl BatchOutcome {
    #[must_use]
    pub fn result(&self) -> SaveResult {
        self.result
    }
}

/// What an outcome means for the room.
#[derive(Debug)]
pub(crate) enum Settled {
    /// It is about a batch that is not out.
    Ignored,
    Stored(StoredBatch),
    /// The same batch has to go again.
    Again,
    Conflict,
    Ended(CloseReason),
}

/// A batch that is in the database. There is no way to one but
/// [`SaveSlot::settle`](crate::slot::SaveSlot::settle), and no other way
/// to turn the updates in it into ones that may be shown and confirmed.
#[derive(Debug)]
pub(crate) struct StoredBatch(pub(crate) Arc<Batch>);

impl StoredBatch {
    pub(crate) fn rows(&self) -> impl Iterator<Item = StoredRow> {
        self.0.rows().map(|row| StoredRow {
            seq: row.seq,
            peer: row.origin.peer,
            update: row.update.stored(),
        })
    }

    /// The notes that are stored now.
    pub(crate) fn notes_kept(&self) -> impl Iterator<Item = NoteKey> {
        self.0.after.kept()
    }

    /// Who waits for which entry. One that has none of its own is as far as the one before it.
    pub(crate) fn tickets(&self) -> impl Iterator<Item = (EditTicket, LogSeq)> {
        let groups = self.0.groups.iter();
        groups.filter_map(|group| {
            let last = group.rows.last();
            Some((
                group.ticket?,
                last.map_or(group.first.before(), |row| row.seq),
            ))
        })
    }
}

/// A row that is in the database.
#[derive(Debug, Clone)]
pub(crate) struct StoredRow {
    pub(crate) seq: LogSeq,
    /// The socket that has it already.
    pub(crate) peer: Option<PeerId>,
    pub(crate) update: StoredUpdate,
}
