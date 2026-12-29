//! Comments on a page: threads, and what people say in them.

use std::collections::BTreeSet;
use std::io;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::line::Line;
use crate::newtypes::is_invisible;
use crate::text::wire_text;
use crate::words::{UnknownWord, words};
use crate::{
    CommentId, EditedThrough, Inline, LinkTarget, Mark, PageId, PageTitle, Person, ThreadId,
    Timestamp, UserId,
};

wire_text! {
    /// The words of a page that a thread is about, as they were when the page was last read with them: one line.
    #[derive(Debug)]
    CommentQuote {
        what: "quote",
        rule: "characters on one line",
        format: "single-line",
        chars: 1..=200,
        normalize: |raw| raw,
        accept: |text| !text.contains(['\n', '\r', '\0']),
        read: as_str,
        typescript: (type = "string"),
    }
}

wire_text! {
    /// One end of a selection in the text of a page: a relative position of Yjs, as
    /// `Y.encodeRelativePosition` writes it, in lower-case hex digits. It stays with its letter while others
    /// type around it.
    #[derive(Debug)]
    DocAnchor {
        what: "position in the text",
        rule: "lower-case hex digits, two for each byte",
        format: "text-anchor",
        chars: 2..=128,
        normalize: |raw| raw,
        accept: |text| text.len() % 2 == 0
            && text.bytes().all(|digit| matches!(digit, b'0'..=b'9' | b'a'..=b'f')),
        read: as_str,
        typescript: (type = "string"),
    }
}

impl DocAnchor {
    /// The bytes that the digits stand for.
    #[must_use]
    pub fn bytes(&self) -> Vec<u8> {
        // The type has taken nothing but pairs of hex digits.
        hex::decode(self.as_str()).unwrap_or_default()
    }
}

/// What a comment says: a line of text as a page has it, with marks, line breaks, mentions and links to pages.
/// Its author replaces it whole.
///
/// It needs visible text, a mention or a link. At most 2,000 characters, 20 people, 20 pages, 200 pieces (a
/// line break is one), 16 KiB as JSON with its links. No colour, no comment on it, no NUL. A mention's `id`
/// is dropped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(try_from = "Vec<Inline>", into = "Vec<Inline>")]
#[schema(min_items = 1, max_items = 200)]
pub struct CommentBody(Vec<Inline>);

/// Why a line is no [`CommentBody`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CommentBodyError {
    #[error("a comment needs some text, a mention or a link to a page")]
    Empty,
    #[error("a comment has at most {} characters", CommentBody::MAX_CHARS)]
    TooLong,
    #[error(
        "a comment has at most {} pieces, and each end of a line is one",
        CommentBody::MAX_PIECES
    )]
    TooManyPieces,
    #[error("a comment mentions at most {} people", CommentBody::MAX_PEOPLE)]
    TooManyPeople,
    #[error("a comment links to at most {} pages", CommentBody::MAX_PAGES)]
    TooManyPages,
    #[error(
        "a comment has at most {} bytes as JSON, with its marks and the addresses of its links",
        CommentBody::MAX_BYTES
    )]
    TooLarge,
    #[error("the text of a comment has no colour")]
    Colored,
    #[error("the text of a comment carries no comment")]
    Commented,
    #[error("a comment cannot have the character NUL")]
    Nul,
}

/// The people and pages that a comment names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommentNames {
    /// Whoever it mentions.
    pub people: BTreeSet<UserId>,
    /// The pages that it links to, as a piece of their own or from some of its text.
    pub pages: BTreeSet<PageId>,
}

impl CommentNames {
    fn add(&mut self, piece: &Inline) {
        match piece {
            Inline::Text { marks, .. } => {
                for mark in marks {
                    if let Mark::Link { href } = mark
                        && let LinkTarget::Page(page) = href.target()
                    {
                        self.pages.insert(page);
                    }
                }
            }
            Inline::LineBreak => {}
            Inline::Mention { user_id, .. } => {
                self.people.insert(*user_id);
            }
            Inline::PageLink { page_id } => {
                self.pages.insert(*page_id);
            }
        }
    }
}

/// Refuses what no comment has. It is not taken out without a word, as the one form of a line would do with a
/// NUL character.
fn refuse(piece: &Inline) -> Result<(), CommentBodyError> {
    match piece {
        Inline::Text { text, marks } => {
            if text.contains('\0') {
                return Err(CommentBodyError::Nul);
            }
            marks.iter().try_for_each(allowed)
        }
        Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => Ok(()),
    }
}

/// Whether the text of a comment may have a mark.
fn allowed(mark: &Mark) -> Result<(), CommentBodyError> {
    match mark {
        Mark::Bold
        | Mark::Italic
        | Mark::Underline
        | Mark::Strike
        | Mark::Code
        | Mark::Link { .. } => Ok(()),
        Mark::Color { .. } => Err(CommentBodyError::Colored),
        Mark::Comment { .. } => Err(CommentBodyError::Commented),
    }
}

/// What a line in its one form has.
#[derive(Debug, Default)]
struct Measure {
    chars: usize,
    named: CommentNames,
    shows_something: bool,
}

impl Measure {
    fn of(line: &[Inline]) -> Self {
        let mut measure = Self::default();
        for piece in line {
            measure.named.add(piece);
            match piece {
                Inline::Text { text, .. } => {
                    measure.chars += text.chars().count();
                    measure.shows_something |= !text.chars().all(is_invisible);
                }
                Inline::LineBreak => {}
                Inline::Mention { .. } | Inline::PageLink { .. } => measure.shows_something = true,
            }
        }
        measure
    }

    /// The first of the limits that `line`, which was measured, is over, in the order in which they are said.
    fn fits(&self, line: &[Inline]) -> Result<(), CommentBodyError> {
        let (people, pages) = (self.named.people.len(), self.named.pages.len());
        let refusals = [
            (!self.shows_something, CommentBodyError::Empty),
            (
                self.chars > CommentBody::MAX_CHARS,
                CommentBodyError::TooLong,
            ),
            (
                line.len() > CommentBody::MAX_PIECES,
                CommentBodyError::TooManyPieces,
            ),
            (
                people > CommentBody::MAX_PEOPLE,
                CommentBodyError::TooManyPeople,
            ),
            (
                pages > CommentBody::MAX_PAGES,
                CommentBodyError::TooManyPages,
            ),
            (!is_small(line), CommentBodyError::TooLarge),
        ];
        let refused = refusals.into_iter().find(|(is_over, _)| *is_over);
        refused.map_or(Ok(()), |(_, why)| Err(why))
    }
}

/// Room for so many bytes, and for none after that.
struct Room(usize);

impl io::Write for Room {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let left = self.0.checked_sub(bytes.len());
        self.0 = left.ok_or(io::ErrorKind::StorageFull)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Whether a line is no more than [`CommentBody::MAX_BYTES`] as JSON, which is how it is stored and sent.
fn is_small(line: &[Inline]) -> bool {
    serde_json::to_writer(Room(CommentBody::MAX_BYTES), line).is_ok()
}

impl CommentBody {
    /// Characters of text, all pieces together.
    pub const MAX_CHARS: usize = 2_000;
    /// Pieces of the line in its one form, and of the line as it is sent.
    pub const MAX_PIECES: usize = 200;
    /// Bytes of the whole of it as JSON, which is how it is stored and sent.
    pub const MAX_BYTES: usize = 16 * 1024;
    /// Different people that it mentions.
    pub const MAX_PEOPLE: usize = 20;
    /// Different pages that it links to.
    pub const MAX_PAGES: usize = 20;

    #[must_use]
    pub fn as_slice(&self) -> &[Inline] {
        &self.0
    }

    /// Whom and what it names.
    #[must_use]
    pub fn named(&self) -> CommentNames {
        let mut named = CommentNames::default();
        self.0.iter().for_each(|piece| named.add(piece));
        named
    }
}

impl TryFrom<Vec<Inline>> for CommentBody {
    type Error = CommentBodyError;

    /// Reads a line in any form, from a request or from the database, and keeps it in its one form
    /// ([`canonical_line`](crate::line::canonical_line)). Its limits are counted on that form, and this is the
    /// only place that makes a body. So what is stored of one reads as the same body again, and nothing that
    /// was taken as one is refused later.
    fn try_from(sent: Vec<Inline>) -> Result<Self, CommentBodyError> {
        if sent.len() > Self::MAX_PIECES {
            return Err(CommentBodyError::TooManyPieces);
        }
        let mut line = Line::default();
        for mut piece in sent {
            refuse(&piece)?;
            if let Inline::Mention { id, .. } = &mut piece {
                *id = None;
            }
            line.push(piece);
        }
        let line = line.finish();
        Measure::of(&line).fits(&line)?;
        Ok(Self(line))
    }
}

impl From<CommentBody> for Vec<Inline> {
    fn from(body: CommentBody) -> Self {
        body.0
    }
}

/// What a new thread is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "on", rename_all = "snake_case")]
pub enum ThreadTarget {
    /// The whole page.
    Page,
    /// The words between two places in the text of the page, as it is when the server has stored everything
    /// that the sender typed. At most 5,000 UTF-16 units in 100 pieces of text, and no more than 20 threads
    /// on one letter. Code takes no comment: of a selection across it, the text around it is what the thread
    /// is about.
    Text { start: DocAnchor, end: DocAnchor },
}

/// A thread to start, with its first comment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NewThread {
    pub target: ThreadTarget,
    pub text: CommentBody,
}

/// A comment to add to a thread, or what a comment says from now on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct CommentInput {
    pub text: CommentBody,
}

/// Whether a thread is still talked about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum ThreadState {
    Open,
    /// Nobody answers in it until somebody opens it again.
    Resolved,
}

words!(ThreadState {
    Open = "open",
    Resolved = "resolved",
});

/// The state that a thread is to have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct SetThreadState {
    pub state: ThreadState,
}

/// What a thread is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ThreadAnchor {
    /// The whole page.
    Page,
    /// Some words of the page.
    Text {
        /// Those words, or their beginning. `null` until the page was read with them.
        quote: Option<CommentQuote>,
    },
    /// Words that are not on the page any more.
    Detached {
        /// What they were, if the page was ever read with them.
        quote: Option<CommentQuote>,
    },
}

impl ThreadAnchor {
    /// Every word that [`ThreadAnchor::kind`] gives.
    pub const KINDS: [&'static str; 3] = ["page", "text", "detached"];

    /// The word for what it is, the same in JSON and in the database.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Page => "page",
            Self::Text { .. } => "text",
            Self::Detached { .. } => "detached",
        }
    }

    /// Reads the two columns that say it.
    ///
    /// # Errors
    ///
    /// For a word that is none of [`ThreadAnchor::KINDS`].
    pub fn from_row(kind: &str, quote: Option<CommentQuote>) -> Result<Self, UnknownWord> {
        match kind {
            "page" => Ok(Self::Page),
            "text" => Ok(Self::Text { quote }),
            "detached" => Ok(Self::Detached { quote }),
            _ => Err(UnknownWord {
                what: "ThreadAnchor",
                word: kind.to_owned(),
            }),
        }
    }
}

/// The state of a thread, with who resolved it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ThreadStatus {
    Open,
    Resolved {
        /// `null` for somebody who has left the workspace.
        by: Option<Person>,
        at: Timestamp,
    },
}

impl ThreadStatus {
    #[must_use]
    pub const fn state(&self) -> ThreadState {
        match self {
            Self::Open => ThreadState::Open,
            Self::Resolved { .. } => ThreadState::Resolved,
        }
    }
}

/// Who wrote a comment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CommentAuthor {
    Person {
        person: Person,
        /// The program that wrote it for them. `null` for somebody at a browser.
        through: Option<EditedThrough>,
    },
    /// Somebody who has left the workspace.
    Gone,
}

/// What a comment says, as far as it can be read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CommentSaid {
    /// What its author wrote.
    Text { text: CommentBody },
    /// What is stored of it is damaged, and nobody can read it. Its author can say it again, and whoever has
    /// full access to the page can delete it.
    Unreadable,
}

/// One comment of a thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Comment {
    pub id: CommentId,
    pub by: CommentAuthor,
    pub said: CommentSaid,
    pub created_at: Timestamp,
    /// When its author changed it last. `null` if never.
    pub edited_at: Option<Timestamp>,
}

/// A conversation about a page, or about some words of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Thread {
    pub id: ThreadId,
    pub page_id: PageId,
    pub anchor: ThreadAnchor,
    pub status: ThreadStatus,
    /// The comment that it began with.
    pub first: Comment,
    /// How many comments came after the first.
    pub replies: u32,
    /// The newest of those. `null` without any.
    pub last: Option<Comment>,
}

/// A page that a comment links to, for a reader who can open it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct LinkedPage {
    pub page_id: PageId,
    pub title: PageTitle,
}

/// What the people and the pages of some comments are called, for one reader.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NamedInComments {
    /// Whoever wrote or resolved one of them, or is mentioned in them, and is in the workspace. Somebody who is
    /// missing has left.
    pub people: Vec<Person>,
    /// The pages that the comments link to, of those that the reader can open.
    pub pages: Vec<LinkedPage>,
}

/// Up to 25 threads of a page, oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ThreadList {
    pub threads: Vec<Thread>,
    /// Where the next part starts; `null` on the last one.
    pub next: Option<ThreadId>,
    pub named: NamedInComments,
}

impl ThreadList {
    /// The most threads in one part. With the first and the last comment of each, that is twice as many comments.
    pub const PART: usize = 25;
}

/// A thread with up to 50 of the comments in it, oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ThreadWithComments {
    pub thread: Thread,
    pub comments: Vec<Comment>,
    /// The last of `comments` if more follow it; `null` on the last part.
    pub next: Option<CommentId>,
    pub named: NamedInComments,
}

impl ThreadWithComments {
    /// The most comments in one part, beside the two that the thread itself shows.
    pub const PART: usize = 50;
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    NewThread::export_all(config)?;
    CommentInput::export_all(config)?;
    SetThreadState::export_all(config)?;
    ThreadList::export_all(config)?;
    ThreadWithComments::export_all(config)
}

#[cfg(test)]
#[path = "comments_tests.rs"]
mod tests;
