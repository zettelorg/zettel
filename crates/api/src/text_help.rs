//! Help with the text of a page: somebody marks words and asks a language model to change them, or to go on from there.
//!
//! What comes back is a suggestion, and nothing of it is stored. Whoever asked puts it on the page, or does not.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::body::left_out;
use crate::newtypes::{composed, is_forbidden, is_invisible, redacted_debug, wire_name};
use crate::text::wire_text;
use crate::{AiRevision, AiTurnFailure, Block, TextHelpId, Timestamp, WrongField};

wire_name! {
    /// A language, in the words of whoever asks for it: `French`, or `français`.
    HelpLanguage, "language", max = 60
}

wire_text! {
    /// What somebody wants to have done with a text, in their own words. White space around it is removed.
    HelpWish {
        what: "instruction",
        rule: "characters that show something, with no control character but a line break or a tab",
        format: "several-lines",
        chars: 1..=2000,
        normalize: |raw| composed(&raw.replace("\r\n", "\n")),
        accept: is_wish,
        read: as_str,
        typescript: (type = "string"),
    }
}
// Somebody's own words, which must not be in a log because somebody printed what holds it.
redacted_debug!(HelpWish);

fn is_wish(text: &str) -> bool {
    let may_be = |c: char| c == '\n' || c == '\t' || !is_forbidden(c);
    text.chars().all(may_be) && !text.chars().all(is_invisible)
}

/// What to do with a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum TextTask {
    /// Write it better, and say the same.
    Improve,
    Shorten,
    Lengthen,
    /// Spelling and grammar alone.
    Correct,
    /// Say it in simpler words.
    Simplify,
    /// Into `language`.
    Translate,
    /// Say what is in it in a few sentences.
    Summarise,
    /// Go on behind `before`.
    Continue,
    /// What `instruction` says: with the marked text, or without one something new.
    Own,
}

/// Asks for help with the text of a page.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NewTextHelp {
    pub task: TextTask,
    /// With `translate`, and only there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub language: Option<HelpLanguage>,
    /// With `own`, and only there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub instruction: Option<HelpWish>,
    /// The marked text, of its first and its last block only what is marked. With every task but `continue`, and `own`
    /// can go without. At most `WIRE_LIMITS.help_text_chars`.
    #[serde(default, deserialize_with = "left_out")]
    pub blocks: Vec<Block>,
    /// What stands before the place where something new is to be written, for a task without marked text: the last of it
    /// is enough. At most `WIRE_LIMITS.help_before_chars`.
    #[serde(default, deserialize_with = "left_out")]
    pub before: Vec<Block>,
}

/// What is to be done, with all that belongs to it: what a [`NewTextHelp`] means.
#[derive(Clone, PartialEq, Eq)]
pub enum HelpAsked {
    Change {
        how: TextChange,
        blocks: Vec<Block>,
    },
    /// Something new, behind this.
    Write {
        wish: Option<HelpWish>,
        before: Vec<Block>,
    },
}

/// What becomes of a marked text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextChange {
    Improve,
    Shorten,
    Lengthen,
    Correct,
    Simplify,
    Translate(HelpLanguage),
    Summarise,
    Own(HelpWish),
}

const fn wrong(field: &'static str, message: &'static str) -> WrongField {
    WrongField { field, message }
}

impl TryFrom<NewTextHelp> for HelpAsked {
    type Error = WrongField;

    fn try_from(said: NewTextHelp) -> Result<Self, WrongField> {
        let NewTextHelp {
            task,
            language,
            instruction,
            blocks,
            before,
        } = said;
        if language.is_some() && task != TextTask::Translate {
            return Err(wrong(
                "language",
                "`language` goes with the task `translate` alone",
            ));
        }
        if instruction.is_some() && task != TextTask::Own {
            return Err(wrong(
                "instruction",
                "`instruction` goes with the task `own` alone",
            ));
        }
        let how = match task {
            TextTask::Improve => TextChange::Improve,
            TextTask::Shorten => TextChange::Shorten,
            TextTask::Lengthen => TextChange::Lengthen,
            TextTask::Correct => TextChange::Correct,
            TextTask::Simplify => TextChange::Simplify,
            TextTask::Summarise => TextChange::Summarise,
            TextTask::Translate => TextChange::Translate(language.ok_or(wrong(
                "language",
                "`translate` needs the `language` to translate into",
            ))?),
            TextTask::Own => {
                let wish = instruction.ok_or(wrong(
                    "instruction",
                    "`own` needs an `instruction` that says what to do",
                ))?;
                if blocks.is_empty() {
                    let wish = Some(wish);
                    return Ok(Self::Write { wish, before });
                }
                TextChange::Own(wish)
            }
            TextTask::Continue => {
                if !blocks.is_empty() {
                    return Err(wrong(
                        "blocks",
                        "`continue` goes on behind `before`, and changes no text",
                    ));
                }
                return Ok(Self::Write { wish: None, before });
            }
        };
        if blocks.is_empty() {
            return Err(wrong(
                "blocks",
                "`blocks` has to have the text that is marked",
            ));
        }
        if !before.is_empty() {
            return Err(wrong(
                "before",
                "`before` goes with a task that writes something new",
            ));
        }
        Ok(Self::Change { how, blocks })
    }
}

/// How far a suggestion has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum TextHelpState {
    /// The model is still writing.
    Running,
    Done,
    /// Whoever asked stopped it, or asked for something else.
    Stopped,
    /// It is longer than the model may write at once, and ends where that was.
    CutOff,
    /// The model would not do it.
    Declined,
    /// Others asked at the same time, and what there is for a day was used before its turn came.
    OverLimit {
        resets_at: Timestamp,
    },
    Failed {
        why: AiTurnFailure,
    },
}

/// A suggestion as far as it has come.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct TextHelpNow {
    pub id: TextHelpId,
    pub state: TextHelpState,
    /// The text that is suggested. A block that is still one of those that were sent has its id. While it is `running` this
    /// is the beginning.
    pub blocks: Vec<Block>,
    /// Send it as `seen` to hear of the next that comes.
    pub revision: AiRevision,
}

/// The text is somebody's page: only how much of it there is may be in a log.
macro_rules! shows_how_much {
    ($($name:ident: $($field:ident),+;)+) => {$(
        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                let mut shown = f.debug_struct(stringify!($name));
                $(shown.field(stringify!($field), &self.$field);)+
                shown.finish_non_exhaustive()
            }
        }
    )+};
}

shows_how_much! {
    NewTextHelp: task, language;
    TextHelpNow: id, state, revision;
}

impl std::fmt::Debug for HelpAsked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Change { how, blocks } => write!(f, "Change({how:?}, {} blocks)", blocks.len()),
            Self::Write { before, .. } => write!(f, "Write(behind {} blocks)", before.len()),
        }
    }
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    NewTextHelp::export_all(config)?;
    TextHelpNow::export_all(config)
}

#[cfg(test)]
#[path = "text_help_tests.rs"]
mod tests;
