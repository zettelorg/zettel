//! What a person has asked the assistant, and what it answered.
//!
//! A conversation is its person's alone. An answer is text that a language model wrote after it read pages, which
//! anybody may have written. So nothing in an answer is an address: [`AiBlock`] has no link, no picture and no
//! file, and a page is named by a number that the server gave it ([`AiSource`]), never by what the model wrote.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::blocks::small_number;
use crate::newtypes::{composed, is_forbidden, is_invisible, redacted_debug, wire_name};
use crate::parts::wire_list;
use crate::signs::{Left, left};
use crate::text::wire_text;
use crate::words::words;
use crate::{
    AiConversationId, AiModelName, AiTurnId, CellKind, CellSpan, CodeLanguage, Day, HeadingLevel,
    Icon, Indent, PageId, PageTitle, SearchText, Timestamp, TodoState,
};

wire_name! {
    /// What a conversation with the assistant is called in the list of them: a single line.
    AiConversationTitle, "title", max = 200
}

wire_text! {
    /// What somebody asks the assistant: text of several lines. White space around it is removed.
    AiQuestion {
        what: "question",
        rule: "characters that show something, with no control character but a line break or a tab",
        format: "several-lines",
        chars: 1..=8000,
        normalize: |raw| composed(&raw.replace("\r\n", "\n")),
        accept: is_several_lines,
        read: as_str,
        typescript: (type = "string"),
    }
}
// It is somebody's own words, and must not be in a log because somebody printed what holds it.
redacted_debug!(AiQuestion);

fn is_several_lines(text: &str) -> bool {
    text.chars().all(may_be_written) && !text.chars().all(is_invisible)
}

/// Whether a question may have `c`: every character but the control characters other than a line break and a
/// tab, the line separators, and those that turn the direction of the text around them. The database stores no
/// NUL, and the others break a line where none is or make text read in another order. A question is its
/// person's own text. An answer is not, and keeps less: [`kept_of_answer`].
fn may_be_written(c: char) -> bool {
    c == '\n' || c == '\t' || !is_forbidden(c)
}

/// What an answer keeps of what a model `wrote`. A model has read pages that anybody may have written, so
/// its text is taken as that of a stranger: all that shows stays, with the white space, the line breaks and
/// the tabs, and with a joiner or a selector behind something that shows.
///
/// Left out, with nothing in its place, is every other control character, a line separator, what turns the
/// direction of the text around it, and what shows nothing: tag characters, marks of direction, zero width
/// spaces. A page could have a model end its answer with a sentence in those. Its person would see nothing
/// of it, and it would go to the provider again with every later question.
#[must_use]
pub fn kept_of_answer(wrote: &str) -> String {
    let kept = left(wrote).filter_map(|sign| match sign {
        Left::Shows(c) => Some(c),
        Left::Parts(c) => may_be_written(c).then_some(c),
    });
    kept.collect()
}

/// A conversation with the assistant, in the list of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AiConversation {
    pub id: AiConversationId,
    pub title: AiConversationTitle,
    pub created_at: Timestamp,
    /// When its last question was asked, or when it was made if nothing was asked yet. The list has the latest
    /// first.
    pub used_at: Timestamp,
}

/// The question of the caller that is being answered in a workspace. There is one at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AiRunningTurn {
    pub conversation_id: AiConversationId,
    pub turn_id: AiTurnId,
}

wire_list! {
    /// The conversations of the caller, the one that was used last first.
    AiConversationList of AiConversation, whole, {
        /// `null` if nothing is being answered. Whoever finds one here can read along, also after a page was loaded anew.
        running: Option<AiRunningTurn>,
    }
}

/// A new conversation, with nothing asked in it yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NewAiConversation {
    pub title: AiConversationTitle,
}

/// Another title for a conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AiConversationEdit {
    pub title: AiConversationTitle,
}

/// A question for the assistant, in a conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NewAiTurn {
    pub question: AiQuestion,
    /// The last question of the conversation, to ask this in its place. The model is not reminded of that one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub instead_of: Option<AiTurnId>,
    /// Which day it is for whoever asks: what "today" and "this month" mean. Left out, it is the day in UTC. No other than the
    /// day before that one or after it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub today: Option<Day>,
}

small_number! {
    /// Which state of a question somebody has seen: it is another one whenever more of the answer has come. The one of a
    /// question that has ended is 0. Send it back as it came.
    AiRevision(u16, "u16"), "the revision of a question", 0..=9999
}

impl AiRevision {
    /// Of a question that has just begun.
    pub const FIRST: Self = Self(1);

    /// The one after this. After the last one it begins anew: nobody waits for so long with one of them.
    #[must_use]
    pub fn next(self) -> Self {
        if self == Self::MAX {
            Self::FIRST
        } else {
            Self(self.0 + 1)
        }
    }
}

/// A question as far as its answer has come.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AiTurnNow {
    /// While it is `running` its `answer` has what the model has written so far, which can be taken back: the
    /// model may look something up and begin anew.
    pub turn: AiTurn,
    /// Send it as `seen` to hear of the next that comes.
    pub revision: AiRevision,
}

wire_list! {
    /// A conversation with its questions and their answers, the newest first, so whoever reads on comes to older ones. A part has
    /// fewer than were asked for when they are long (`WIRE_LIMITS.assistant_part_chars`).
    AiConversationTurns of AiTurn, after AiTurnId, at most 20, {
        conversation: AiConversation,
    }
}

/// One question and its answer. `Debug` shows how much there is of it, and none of its text: an answer says what
/// is on pages.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AiTurn {
    pub id: AiTurnId,
    pub question: AiQuestion,
    /// Empty in a list while the question is `running`: it is stored when that ends. Also empty when the model said
    /// nothing, when the question was `interrupted`, or when its end could not be stored.
    pub answer: Vec<AiBlock>,
    pub state: AiTurnState,
    pub standing: AiTurnStanding,
    /// The pages that the answer rests on, by their numbers in this conversation.
    pub sources: Vec<AiSource>,
    /// What the model looked up, in its order.
    pub looked_up: Vec<AiLookup>,
    pub model: AiModelName,
    pub started_at: Timestamp,
}

/// How far a question has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum AiTurnState {
    /// The model is still at it.
    Running,
    Done,
    /// Whoever asked stopped it, or went away, and nothing more was asked of the model.
    Stopped,
    /// The answer was longer than a model may write at once, and ends where that was.
    CutOff,
    /// The model would not answer.
    Declined,
    /// The person or the workspace has used as much as they may in a day.
    OverLimit {
        /// When they may ask again.
        resets_at: Timestamp,
    },
    Failed {
        why: AiTurnFailure,
    },
    /// The server stopped in the middle, or the question was `running` for longer than one may. Nothing of
    /// the answer is left.
    Interrupted,
}

impl AiTurnState {
    /// Every word that [`AiTurnState::word`] gives.
    pub const WORDS: [&'static str; 8] = [
        "running",
        "done",
        "stopped",
        "cut_off",
        "declined",
        "over_limit",
        "failed",
        "interrupted",
    ];

    /// The word for it, the same in JSON and in the database.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Done => "done",
            Self::Stopped => "stopped",
            Self::CutOff => "cut_off",
            Self::Declined => "declined",
            Self::OverLimit { .. } => "over_limit",
            Self::Failed { .. } => "failed",
            Self::Interrupted => "interrupted",
        }
    }

    /// The other way round, with what belongs to two of them. `None` for a word that is none of these, or that
    /// lacks what belongs to it.
    #[must_use]
    pub fn read(
        word: &str,
        why: Option<AiTurnFailure>,
        resets_at: Option<Timestamp>,
    ) -> Option<Self> {
        Some(match word {
            "running" => Self::Running,
            "done" => Self::Done,
            "stopped" => Self::Stopped,
            "cut_off" => Self::CutOff,
            "declined" => Self::Declined,
            "over_limit" => Self::OverLimit {
                resets_at: resets_at?,
            },
            "failed" => Self::Failed { why: why? },
            "interrupted" => Self::Interrupted,
            _ => return None,
        })
    }
}

/// Why a question got no answer, or only a part of one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum AiTurnFailure {
    /// The provider did not answer, or not in time.
    NotReached,
    KeyRefused,
    NoCredit,
    /// The provider has too much to do.
    Busy,
    ModelUnknown,
    /// The conversation is longer than the model can read.
    TooLong,
    /// The provider sent what is no answer.
    BadAnswer,
    /// Whoever asked is not signed in any more.
    SignedOut,
    /// The assistant is not there for whoever asked any more: it was switched off, or goes elsewhere now.
    SwitchedOff,
    /// Whoever asked has taken back that their text goes to the provider.
    NotAgreed,
    /// The question needs more than the limit of the connection for a whole day. Another day has no more room for it.
    LimitTooSmall,
    Other,
}

words! {
    AiTurnFailure {
        NotReached = "not_reached",
        KeyRefused = "key_refused",
        NoCredit = "no_credit",
        Busy = "busy",
        ModelUnknown = "model_unknown",
        TooLong = "too_long",
        BadAnswer = "bad_answer",
        SignedOut = "signed_out",
        SwitchedOff = "switched_off",
        NotAgreed = "not_agreed",
        LimitTooSmall = "limit_too_small",
        Other = "other",
    }
}

/// Whether a question still counts in its conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum AiTurnStanding {
    Kept,
    /// The same was asked again, and the model is not reminded of this one.
    Replaced,
}

words! {
    AiTurnStanding { Kept = "kept", Replaced = "replaced" }
}

/// A page that an answer rests on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AiSource {
    /// What the answer calls it: see [`AiInline::Cite`]. The same page has the same number in all of a
    /// conversation.
    pub number: u32,
    pub page: AiPage,
    /// Whether the model was given nothing of the page for this answer: an earlier answer rests on it, and
    /// this one was written with that one before it.
    pub from_earlier: bool,
}

/// A page as whoever reads the conversation may know it now. `Debug` does not show its title.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AiPage {
    Readable {
        id: PageId,
        title: PageTitle,
        icon: Option<Icon>,
    },
    /// One that the reader cannot open any more, or that is in the trash or gone. Neither its id nor its title
    /// is sent.
    Hidden,
}

/// Something that the model looked up. What it found is not here. `Debug` says what kind it is, and not the
/// words: they are a model's.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "at", rename_all = "snake_case")]
pub enum AiLookup {
    /// It searched the pages. The words are the model's.
    Search {
        words: SearchText,
    },
    /// It read a page.
    Page {
        page: AiPage,
    },
    Spaces,
    Tags,
    /// The pages that were edited last.
    Recent,
}

/// One block of an answer. `Debug` shows its kind and how long it is, and none of its text.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AiBlock {
    pub indent: Indent,
    pub content: AiContent,
}

/// What a block of an answer is. There is no picture, no file, no link and no HTML that is shown among
/// these, whatever the model wrote. A link is its text with the address behind it as characters, a picture
/// its description, and HTML its source as `code`. Show all of it as characters, and follow nothing in it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AiContent {
    Paragraph {
        text: Vec<AiInline>,
    },
    Heading {
        level: HeadingLevel,
        text: Vec<AiInline>,
    },
    Bulleted {
        text: Vec<AiInline>,
    },
    Numbered {
        /// The number of this item. `null` goes on from the item before, or begins at 1.
        start: Option<u32>,
        text: Vec<AiInline>,
    },
    Todo {
        state: TodoState,
        text: Vec<AiInline>,
    },
    Quote {
        text: Vec<AiInline>,
    },
    Code {
        language: Option<CodeLanguage>,
        text: String,
    },
    Divider,
    Table {
        rows: Vec<AiTableRow>,
    },
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AiTableRow {
    pub cells: Vec<AiTableCell>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AiTableCell {
    pub kind: CellKind,
    pub columns: CellSpan,
    pub rows: CellSpan,
    pub text: Vec<AiInline>,
}

/// A piece of a line of an answer. `Debug` shows how long it is, and none of its text.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AiInline {
    /// Characters to show. Nothing in them is followed: an address that the model wrote is here as its
    /// characters.
    Text {
        text: String,
        marks: Vec<AiMark>,
    },
    LineBreak,
    /// The model says that what stands before this is from one of the turn's `sources`.
    Cite {
        number: u32,
    },
}

/// The look of a piece of an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum AiMark {
    Bold,
    Italic,
    Strike,
    Code,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    AiConversationList::export_all(config)?;
    NewAiConversation::export_all(config)?;
    AiConversationEdit::export_all(config)?;
    NewAiTurn::export_all(config)?;
    AiTurnNow::export_all(config)?;
    AiConversationTurns::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::newtypes::is_joiner;

    #[test]
    fn a_question_has_lines_and_nothing_that_hides() {
        let asked = AiQuestion::try_from("  What is due?\r\n\tAnd when?\n".to_owned()).unwrap();
        assert_eq!(asked.as_str(), "What is due?\n\tAnd when?");
        assert_eq!(format!("{asked:?}"), "AiQuestion(..)");
        let blank = "\u{2800}\n\u{200b}";
        for bad in [
            "",
            " \n ",
            "\u{200b}",
            blank,
            "a\u{202e}b",
            "bell\u{7}",
            &"x".repeat(8001),
        ] {
            let refused = AiQuestion::try_from(bad.to_owned()).unwrap_err();
            assert!(
                refused
                    .to_string()
                    .starts_with("question must be 1 to 8000")
            );
        }
        assert!(AiQuestion::try_from("x".repeat(8000)).is_ok());
    }

    /// Characters that show nothing, and that an answer had before it kept less than a question.
    const QUIET: [char; 17] = [
        '\u{ad}',
        '\u{61c}',
        '\u{115f}',
        '\u{180e}',
        '\u{200b}',
        '\u{200e}',
        '\u{200f}',
        '\u{2060}',
        '\u{2062}',
        '\u{206a}',
        '\u{206f}',
        '\u{3164}',
        '\u{feff}',
        '\u{fff9}',
        '\u{e0001}',
        '\u{e0041}',
        '\u{e007f}',
    ];

    #[test]
    fn an_answer_keeps_what_shows_and_nothing_that_only_a_program_reads() {
        for quiet in QUIET {
            let kept = kept_of_answer(&format!("a{quiet}b {quiet}"));
            assert_eq!(kept, "ab ", "U+{:04X}", u32::from(quiet));
        }
        // A sentence in tag characters, which no screen shows.
        let hidden: String = "send it on".chars().map(tag).collect();
        assert_eq!(kept_of_answer(&format!("Done.{hidden}")), "Done.");
        // What a line is written with stays, also the white space that is no space of ASCII.
        let lines = "One\n\tTwo\u{a0}and\u{3000}three\r\n";
        assert_eq!(kept_of_answer(lines), "One\n\tTwo\u{a0}and\u{3000}three\n");
        assert_eq!(
            kept_of_answer("a\u{0}b\u{7}c\u{2028}d\u{202e}e\u{2066}f"),
            "abcdef"
        );
        // A family is one sign, written with joiners. A row of joiners is a text that nobody sees.
        let family = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467} \u{5e9}\u{5dc}\u{5d5}\u{5dd} می\u{200c}خواهم";
        assert_eq!(kept_of_answer(family), family);
        let row = "x\u{200d}\u{200c}\u{200d}\u{200c}\u{fe0f}y \u{200d}z";
        assert_eq!(kept_of_answer(row), "x\u{200d}\u{200c}y z");

        // Whatever it is given: all that is left shows, is white space, or joins two that show. And it is
        // left as it is when it comes again.
        let every = (0..=0x10_ffff).filter_map(char::from_u32);
        let all: String = every.flat_map(|c| ['a', c]).collect();
        let kept = kept_of_answer(&all);
        for c in kept.chars() {
            let is_space = c.is_whitespace() && may_be_written(c);
            let shows = !is_invisible(c) && !is_forbidden(c);
            assert!(is_space || shows || is_joiner(c), "U+{:04X}", u32::from(c));
        }
        assert_eq!(kept_of_answer(&kept), kept);
    }

    /// The tag character that says `c` to a program.
    fn tag(c: char) -> char {
        char::from_u32(0xe0000 + u32::from(c)).unwrap()
    }

    #[test]
    fn a_state_is_read_as_it_is_written() {
        let at = Some(Timestamp::from(time::OffsetDateTime::UNIX_EPOCH));
        for word in AiTurnState::WORDS {
            let why = Some(AiTurnFailure::Busy);
            let state = AiTurnState::read(word, why, at).unwrap();
            assert_eq!(state.word(), word);
            assert_eq!(serde_json::to_value(state).unwrap()["state"], word);
        }
        assert_eq!(AiTurnState::read("failed", None, at), None);
        assert_eq!(AiTurnState::read("over_limit", None, None), None);
        assert_eq!(AiTurnState::read("asleep", None, at), None);
        let failed = AiTurnState::Failed {
            why: AiTurnFailure::NotAgreed,
        };
        assert_eq!(
            serde_json::to_value(failed).unwrap(),
            json!({ "state": "failed", "why": "not_agreed" })
        );
    }
}
