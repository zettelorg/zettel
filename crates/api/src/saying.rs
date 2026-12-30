//! What a request says in a comment, and what it says that about.
//!
//! The text is Markdown or the pieces of a line, and [`CommentWords`] is the one reading of the two fields. The server
//! makes a [`CommentBody`] of it: only there is Markdown read, with the names that whoever writes can see.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::text::wire_text;
use crate::{Comment, CommentBody, CommentSaid, DocAnchor, ThreadId, WrongField};

wire_text! {
    /// A comment in Markdown: paragraphs of text with bold, italic, code and links, mentions as
    /// `[@Name](zettel:user/<id>)` and pages as `[Title](zettel:page/<id>)`. No headings, lists, tables or pictures.
    #[derive(Debug)]
    CommentMarkdown {
        what: "comment",
        rule: "characters of Markdown, without the character NUL",
        format: "several-lines",
        chars: 1..=65_536,
        normalize: |raw| raw,
        accept: |text| !text.contains('\0'),
        read: as_str,
        typescript: (type = "string"),
    }
}

wire_text! {
    /// Words of a page, as they are read or as Markdown: of one paragraph, list item, heading or cell.
    #[derive(Debug)]
    QuotedWords {
        what: "quote",
        rule: "characters, without the character NUL",
        format: "several-lines",
        chars: 1..=10_000,
        normalize: |raw| raw,
        accept: |text| !text.trim().is_empty() && !text.contains('\0'),
        read: as_str,
        typescript: (type = "string"),
    }
}

/// What somebody says, before the Markdown is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommentWords {
    Line(CommentBody),
    Markdown(CommentMarkdown),
}

impl CommentWords {
    fn read(
        markdown: Option<CommentMarkdown>,
        text: Option<CommentBody>,
    ) -> Result<Self, WrongField> {
        match (markdown, text) {
            (Some(markdown), None) => Ok(Self::Markdown(markdown)),
            (None, Some(text)) => Ok(Self::Line(text)),
            (Some(_), Some(_)) => Err(WrongField {
                field: "text",
                message: "say only one of `markdown` and `text`: each of them is the whole comment",
            }),
            (None, None) => Err(WrongField {
                field: "markdown",
                message: "say what the comment says, in `markdown`",
            }),
        }
    }

    /// The two fields, `markdown` and `text`, of which one is there.
    fn said(self) -> (Option<CommentMarkdown>, Option<CommentBody>) {
        match self {
            Self::Markdown(markdown) => (Some(markdown), None),
            Self::Line(text) => (None, Some(text)),
        }
    }
}

/// What a comment says, or says from now on: `markdown` or `text`, one of them.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema, TS)]
pub struct CommentInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub markdown: Option<CommentMarkdown>,
    /// The same as pieces of a line, for a program that has them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub text: Option<CommentBody>,
}

impl TryFrom<CommentInput> for CommentWords {
    type Error = WrongField;

    fn try_from(CommentInput { markdown, text }: CommentInput) -> Result<Self, WrongField> {
        Self::read(markdown, text)
    }
}

/// How a program of ours says it.
impl From<CommentWords> for CommentInput {
    fn from(words: CommentWords) -> Self {
        let (markdown, text) = words.said();
        Self { markdown, text }
    }
}

/// What a new thread is about, by the places in the text that an editor names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThreadTarget {
    /// The whole page.
    Page,
    /// The words between two places in the text of the page, as it is when the server has stored everything
    /// that the sender typed. At most 5,000 UTF-16 units in 100 pieces of text, and no more than 20 threads
    /// on one letter. Code takes no comment: of a selection across it, the text around it is what the thread
    /// is about.
    Text { start: DocAnchor, end: DocAnchor },
}

/// A thread to start, with its first comment. With `start` and `end` it is about the words between these two places,
/// and without them about the whole page. It says `markdown` or `text`, one of them.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema, TS)]
pub struct NewThread {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub start: Option<DocAnchor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub end: Option<DocAnchor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub markdown: Option<CommentMarkdown>,
    /// The same as pieces of a line, for a program that has them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub text: Option<CommentBody>,
}

/// A thread to start. See [`NewThread`], which is how a request says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadStart {
    pub target: ThreadTarget,
    pub says: CommentWords,
}

impl TryFrom<NewThread> for ThreadStart {
    type Error = WrongField;

    fn try_from(said: NewThread) -> Result<Self, WrongField> {
        let NewThread {
            start,
            end,
            markdown,
            text,
        } = said;
        let missing = |field| WrongField {
            field,
            message: "say both `start` and `end`, or neither for a thread about the whole page",
        };
        let target = match (start, end) {
            (None, None) => ThreadTarget::Page,
            (Some(start), Some(end)) => ThreadTarget::Text { start, end },
            (None, Some(_)) => return Err(missing("start")),
            (Some(_), None) => return Err(missing("end")),
        };
        Ok(Self {
            target,
            says: CommentWords::read(markdown, text)?,
        })
    }
}

/// How a program of ours says it.
impl From<ThreadStart> for NewThread {
    fn from(thread: ThreadStart) -> Self {
        let (start, end) = match thread.target {
            ThreadTarget::Page => (None, None),
            ThreadTarget::Text { start, end } => (Some(start), Some(end)),
        };
        let (markdown, text) = thread.says.said();
        Self {
            start,
            end,
            markdown,
            text,
        }
    }
}

/// A comment on a page: an answer in the thread `thread_id`, or a new thread, about the words `quote` or about the whole
/// page. It says `markdown` or `text`, one of them.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema, TS)]
pub struct AddComment {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub markdown: Option<CommentMarkdown>,
    /// The words of the page that it is about, copied from there. They have to be in one place alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub quote: Option<QuotedWords>,
    /// The thread that it answers in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub thread_id: Option<ThreadId>,
    /// The same as `markdown` as pieces of a line, for a program that has them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub text: Option<CommentBody>,
}

/// What a comment is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommentPlace {
    /// It begins a thread about the page.
    Page,
    /// It begins a thread about these words of it.
    Quote(QuotedWords),
    /// It answers in this one.
    Thread(ThreadId),
}

/// A comment to write. See [`AddComment`], which is how a request says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remark {
    pub on: CommentPlace,
    pub says: CommentWords,
}

impl TryFrom<AddComment> for Remark {
    type Error = WrongField;

    fn try_from(said: AddComment) -> Result<Self, WrongField> {
        let AddComment {
            markdown,
            quote,
            thread_id,
            text,
        } = said;
        let on = match (quote, thread_id) {
            (None, None) => CommentPlace::Page,
            (Some(quote), None) => CommentPlace::Quote(quote),
            (None, Some(thread)) => CommentPlace::Thread(thread),
            (Some(_), Some(_)) => {
                return Err(WrongField {
                    field: "quote",
                    message: "say only one of `quote` and `thread_id`: a thread is about its own words already, and \
                              `quote` begins a new one",
                });
            }
        };
        Ok(Self {
            on,
            says: CommentWords::read(markdown, text)?,
        })
    }
}

/// How a program of ours says it.
impl From<Remark> for AddComment {
    fn from(remark: Remark) -> Self {
        let (markdown, text) = remark.says.said();
        let said = Self {
            markdown,
            text,
            ..Self::default()
        };
        match remark.on {
            CommentPlace::Page => said,
            CommentPlace::Quote(quote) => Self {
                quote: Some(quote),
                ..said
            },
            CommentPlace::Thread(thread) => Self {
                thread_id: Some(thread),
                ..said
            },
        }
    }
}

/// A comment that was just written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AddedComment {
    /// The thread that it is in. Send it as `thread_id` to answer there.
    pub thread_id: ThreadId,
    pub comment: Comment,
}

/// A comment that says something else now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ChangedComment {
    pub comment: Comment,
    /// What it said before. Send its `markdown` to undo the change, or its `text`, which is exactly what it was.
    pub was: CommentSaid,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    CommentInput::export_all(config)?;
    NewThread::export_all(config)?;
    AddComment::export_all(config)?;
    AddedComment::export_all(config)?;
    ChangedComment::export_all(config)
}

#[cfg(test)]
#[path = "saying_tests.rs"]
mod tests;
