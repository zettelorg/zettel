//! What a program writes on a page: what a request says about it, in plain fields, and what that means.
//!
//! [`WriteMarkdown`] and [`WriteBody`] are the requests. [`MarkdownWrite`] and [`BodyWrite`] are what the server does,
//! and only the `TryFrom` here makes one of the other: so fields that do not go together are refused in one place. The files
//! that come with a text are in `sent_file.rs`.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::body::left_out;
use crate::sent_file::sent_files;
use crate::text::wire_text;
use crate::{
    AndFiles, Block, MarkdownLoss, MarkdownVersion, PageVersion, SentFile, TextExchange, VersionId,
    WrongBody, WrongField,
};

wire_text! {
    /// All that a heading of a page says, with or without the `#` in front of it.
    #[derive(Debug)]
    HeadingWords {
        what: "heading",
        rule: "characters, and not only white space",
        format: "several-lines",
        chars: 1..=10_000,
        // To the letter: it is looked for on the page.
        normalize: |raw| raw,
        accept: |text| !text.trim().is_empty(),
        read: as_str,
        typescript: (type = "string"),
    }
}

/// `append` adds text, `replace` makes it all there is, and `exchange` puts other text in the place of single pieces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum WriteMode {
    Append,
    Replace,
    Exchange,
}

/// What to do with the text of a page. `append` and `replace` take `markdown`, and `exchange` takes `pieces`.
/// `heading` goes with `append` alone. What is as before keeps all it has, also what Markdown cannot say.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema, TS)]
pub struct WriteMarkdown {
    /// Needed with `markdown`. Only `pieces` alone say `exchange`, and `markdown` with a `heading` says `append`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub mode: Option<WriteMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false, max_length = 8_388_608)]
    #[ts(optional)]
    pub markdown: Option<String>,
    /// What a heading of the page says. The text goes to the end of what stands under it. Left out, it goes to the end
    /// of the page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub heading: Option<HeadingWords>,
    /// 1 to 50, and no two may overlap.
    #[serde(
        default,
        deserialize_with = "left_out",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub pieces: Vec<TextExchange>,
    /// Files for the text, up to 10. It shows one as `![a map](file:0)` or `[the plan](file:1)`, by its place in this list,
    /// and those that it does not name go to its end.
    #[serde(
        default,
        deserialize_with = "sent_files",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub files: Vec<SentFile>,
    /// The version that was read: nothing is written if the page has another one by now. Left out, it is written
    /// whatever is there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub expected: Option<MarkdownVersion>,
}

/// A change of the Markdown of a page. See [`WriteMarkdown`], which is how a request says it. `expected` is the version
/// that whoever sends it has read, if they say one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkdownWrite {
    Append {
        markdown: String,
        /// `None`: at the end of the page.
        under: Option<HeadingWords>,
        expected: Option<MarkdownVersion>,
    },
    Replace {
        markdown: String,
        expected: Option<MarkdownVersion>,
    },
    Exchange {
        /// One at least.
        pieces: Vec<TextExchange>,
        expected: Option<MarkdownVersion>,
    },
}

impl MarkdownWrite {
    /// Adds text at the end of the page, whatever is there.
    #[must_use]
    pub fn append(markdown: String) -> Self {
        Self::Append {
            markdown,
            under: None,
            expected: None,
        }
    }
}

const NO_MODE: WrongField = WrongField {
    field: "mode",
    message: "say what to do as `mode`: `append` adds `markdown` at the end or under a `heading`, `replace` makes it \
              all there is, and `exchange` puts other text in the place of `pieces`",
};

const NO_MARKDOWN: WrongField = WrongField {
    field: "markdown",
    message: "say the text as `markdown`: `append` and `replace` need it",
};

const MARKDOWN_BESIDE_PIECES: WrongField = WrongField {
    field: "markdown",
    message: "leave out `markdown`: `exchange` takes the new text from the `new` of each of the `pieces`",
};

const NO_PIECES: WrongField = WrongField {
    field: "pieces",
    message: "say at least one of `pieces`, with the `old` text of the page and the `new` one",
};

const PIECES_BESIDE_MARKDOWN: WrongField = WrongField {
    field: "pieces",
    message: "leave out `pieces`, or say `exchange` as `mode` and leave out `markdown`",
};

const HEADING_ELSEWHERE: WrongField = WrongField {
    field: "heading",
    message: "leave out `heading`: it says where `append` puts the text, and nothing else has a use for it",
};

/// A heading beside something else than `append`.
fn no_heading(heading: Option<&HeadingWords>) -> Result<(), WrongField> {
    heading.map_or(Ok(()), |_| Err(HEADING_ELSEWHERE))
}

impl TryFrom<WriteMarkdown> for AndFiles<MarkdownWrite> {
    type Error = WrongBody;

    fn try_from(mut said: WriteMarkdown) -> Result<Self, WrongBody> {
        let files = std::mem::take(&mut said.files);
        // Files can be all that somebody wants to add.
        let adds = said.pieces.is_empty() && matches!(said.mode, None | Some(WriteMode::Append));
        if !files.is_empty() && adds && said.markdown.is_none() {
            said.mode = Some(WriteMode::Append);
            said.markdown = Some(String::new());
        }
        Self::of(MarkdownWrite::without_files(said)?, files)
    }
}

impl MarkdownWrite {
    /// What the other fields mean. Whoever asks has taken the files.
    fn without_files(said: WriteMarkdown) -> Result<Self, WrongField> {
        let WriteMarkdown {
            mode,
            markdown,
            heading,
            pieces,
            files: _,
            expected,
        } = said;
        // Each of these means one thing and takes nothing away unasked. A text alone could be either of two.
        let mode = mode.or(match (&markdown, &heading, pieces.is_empty()) {
            (None, _, false) => Some(WriteMode::Exchange),
            (Some(_), Some(_), true) => Some(WriteMode::Append),
            (Some(_), None, _) | (Some(_), Some(_), false) | (None, _, true) => None,
        });
        match (mode.ok_or(NO_MODE)?, markdown) {
            (WriteMode::Exchange, Some(_)) => Err(MARKDOWN_BESIDE_PIECES),
            (WriteMode::Exchange, None) if pieces.is_empty() => Err(NO_PIECES),
            (WriteMode::Exchange, None) => {
                no_heading(heading.as_ref())?;
                Ok(Self::Exchange { pieces, expected })
            }
            (WriteMode::Append | WriteMode::Replace, _) if !pieces.is_empty() => {
                Err(PIECES_BESIDE_MARKDOWN)
            }
            (WriteMode::Append | WriteMode::Replace, None) => Err(NO_MARKDOWN),
            (WriteMode::Append, Some(markdown)) => Ok(Self::Append {
                markdown,
                under: heading,
                expected,
            }),
            (WriteMode::Replace, Some(markdown)) => {
                no_heading(heading.as_ref())?;
                Ok(Self::Replace { markdown, expected })
            }
        }
    }
}

/// How a program of ours says it.
impl From<MarkdownWrite> for WriteMarkdown {
    fn from(write: MarkdownWrite) -> Self {
        match write {
            MarkdownWrite::Append {
                markdown,
                under,
                expected,
            } => Self {
                mode: Some(WriteMode::Append),
                markdown: Some(markdown),
                heading: under,
                expected,
                ..Self::default()
            },
            MarkdownWrite::Replace { markdown, expected } => Self {
                mode: Some(WriteMode::Replace),
                markdown: Some(markdown),
                expected,
                ..Self::default()
            },
            MarkdownWrite::Exchange { pieces, expected } => Self {
                mode: Some(WriteMode::Exchange),
                pieces,
                expected,
                ..Self::default()
            },
        }
    }
}

/// What became of one of the `pieces`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ExchangedPiece {
    /// How many places of the page have the new text now.
    pub changed: u32,
    /// How many others are only like it, written with other escapes, quotes or spaces. They are as they were. It is
    /// counted for a piece with `all`, and is 0 for every other.
    pub alike: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct WrittenMarkdown {
    /// The version with the change. As `expected` of a `replace` it only does for whoever has read the whole page and
    /// said so with `expected`. After `append`, and for everybody else, it does for the next `exchange` or `append`.
    pub version: MarkdownVersion,
    /// What was on the page before: restore this version to undo the change. `null` after `append`, which is undone by
    /// exchanging the new text for `""`, with some of the text around it if the page had the same before. `null` too if
    /// nothing was changed.
    pub undo_version_id: Option<VersionId>,
    /// What the Markdown said and a page cannot hold, and what changed blocks had to give up.
    pub lost: Vec<MarkdownLoss>,
    /// What became of each of the `pieces`, in their order. Empty if there were none.
    pub pieces: Vec<ExchangedPiece>,
    /// The line that shows each of the `files`, in their order. Left out if none came.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
}

/// `append` adds blocks, and `replace` makes them all there is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum BlocksMode {
    Append,
    Replace,
}

/// What to do with the content of a page, as blocks. One that has the id of a block on the page takes its place; one
/// without an id is new, unless it equals a block that is there. `heading` goes with `append` alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct WriteBody {
    pub mode: BlocksMode,
    pub blocks: Vec<Block>,
    /// What a heading of the page says. The blocks go to the end of what stands under it. Left out, they go to the end
    /// of the page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub heading: Option<HeadingWords>,
    /// The version that was read: nothing is written if the page has another one by now. Left out, it is written
    /// whatever is there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub expected: Option<PageVersion>,
}

/// A change of the blocks of a page. See [`WriteBody`], which is how a request says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BodyWrite {
    Append {
        blocks: Vec<Block>,
        /// `None`: at the end of the page.
        under: Option<HeadingWords>,
        expected: Option<PageVersion>,
    },
    Replace {
        blocks: Vec<Block>,
        expected: Option<PageVersion>,
    },
}

impl TryFrom<WriteBody> for BodyWrite {
    type Error = WrongField;

    fn try_from(said: WriteBody) -> Result<Self, WrongField> {
        let WriteBody {
            mode,
            blocks,
            heading,
            expected,
        } = said;
        match mode {
            BlocksMode::Append => Ok(Self::Append {
                blocks,
                under: heading,
                expected,
            }),
            BlocksMode::Replace => {
                no_heading(heading.as_ref())?;
                Ok(Self::Replace { blocks, expected })
            }
        }
    }
}

/// How a program of ours says it.
impl From<BodyWrite> for WriteBody {
    fn from(write: BodyWrite) -> Self {
        match write {
            BodyWrite::Append {
                blocks,
                under,
                expected,
            } => Self {
                mode: BlocksMode::Append,
                blocks,
                heading: under,
                expected,
            },
            BodyWrite::Replace { blocks, expected } => Self {
                mode: BlocksMode::Replace,
                blocks,
                heading: None,
                expected,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct WrittenBody {
    /// The version with the change. It does as `expected` for whoever has read the page and said so with `expected`.
    /// After `append`, and for everybody else, it does not: somebody may have written something that the caller has
    /// not read.
    pub version: PageVersion,
    /// What was on the page before: restore this version to undo the change. `null` after `append`, and if the page had
    /// these blocks already.
    pub undo_version_id: Option<VersionId>,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    WriteMarkdown::export_all(config)?;
    WrittenMarkdown::export_all(config)?;
    WriteBody::export_all(config)?;
    WrittenBody::export_all(config)
}

#[cfg(test)]
#[path = "write_tests.rs"]
mod tests;
