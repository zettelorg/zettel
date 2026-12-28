//! Comments on a page: threads, and what people say in them.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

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

/// What a comment says: one line of text as a page has it, with marks, line breaks, mentions of people and links
/// to pages. Its author replaces it whole.
///
/// It needs text that shows, a mention or a link. At most 2,000 characters in 200 pieces, 20 people and 20
/// pages. No colour, no comment on it, no NUL character. The `id` of a mention is dropped.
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
    #[error("a comment has at most {} pieces", CommentBody::MAX_PIECES)]
    TooManyPieces,
    #[error("a comment mentions at most {} people", CommentBody::MAX_PEOPLE)]
    TooManyPeople,
    #[error("a comment links to at most {} pages", CommentBody::MAX_PAGES)]
    TooManyPages,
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

/// What a line has, counted while it is read.
#[derive(Debug, Default)]
struct Measure {
    chars: usize,
    named: CommentNames,
    shows_something: bool,
}

impl Measure {
    /// Counts a piece, and takes from it what a comment does not keep.
    fn take(&mut self, piece: &mut Inline) -> Result<(), CommentBodyError> {
        self.named.add(piece);
        match piece {
            Inline::Text { text, marks } => {
                if text.contains('\0') {
                    return Err(CommentBodyError::Nul);
                }
                self.chars += text.chars().count();
                self.shows_something |= !text.chars().all(is_invisible);
                marks.iter().try_for_each(allowed)
            }
            Inline::LineBreak => Ok(()),
            Inline::Mention { id, .. } => {
                *id = None;
                self.shows_something = true;
                Ok(())
            }
            Inline::PageLink { .. } => {
                self.shows_something = true;
                Ok(())
            }
        }
    }

    /// The first of the limits that it is over, in the order in which they are said.
    fn fits(&self, pieces: usize) -> Result<(), CommentBodyError> {
        let (people, pages) = (self.named.people.len(), self.named.pages.len());
        let refusals = [
            (!self.shows_something, CommentBodyError::Empty),
            (
                self.chars > CommentBody::MAX_CHARS,
                CommentBodyError::TooLong,
            ),
            (
                pieces > CommentBody::MAX_PIECES,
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
        ];
        let refused = refusals.into_iter().find(|(is_over, _)| *is_over);
        refused.map_or(Ok(()), |(_, why)| Err(why))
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

impl CommentBody {
    /// Characters of text, all pieces together.
    pub const MAX_CHARS: usize = 2_000;
    pub const MAX_PIECES: usize = 200;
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

    fn try_from(mut line: Vec<Inline>) -> Result<Self, CommentBodyError> {
        let mut measure = Measure::default();
        line.iter_mut().try_for_each(|piece| measure.take(piece))?;
        measure.fits(line.len())?;
        Ok(Self(line))
    }
}

impl From<CommentBody> for Vec<Inline> {
    fn from(body: CommentBody) -> Self {
        body.0
    }
}

/// What a new thread is about. Only the whole page can be named so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "on", rename_all = "snake_case")]
pub enum ThreadTarget {
    /// The whole page.
    Page,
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

/// One comment of a thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Comment {
    pub id: CommentId,
    pub by: CommentAuthor,
    pub text: CommentBody,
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

/// Up to 50 threads of a page, oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ThreadList {
    pub threads: Vec<Thread>,
    /// Where the next part starts; `null` on the last one.
    pub next: Option<ThreadId>,
    pub named: NamedInComments,
}

/// A thread with everything that was said in it, oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ThreadWithComments {
    pub thread: Thread,
    pub comments: Vec<Comment>,
    pub named: NamedInComments,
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
