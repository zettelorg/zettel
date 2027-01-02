//! Which model reads the pages for search by meaning, as an admin of the server chooses it, and where the text of the pages
//! goes for that, as everybody can read it.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::blocks::small_number;
use crate::text::wire_text;
use crate::{
    AiAddress, AiConnectionId, AiConnectionName, AiDestination, AiFailure, AiModelName,
    MeaningTrialId, Timestamp, WrongField,
};

small_number! {
    /// How many numbers a model gives for a text.
    MeaningNumbers(u16, "u16"), "the count of numbers", 32..=4096
}

wire_text! {
    /// What stands in front of every question or of every piece of a page, as the maker of a model wants it. It is sent as it
    /// is, also with a space at its end.
    #[derive(Debug)]
    MeaningPrefix {
        what: "text in front",
        rule: "text without control characters but line breaks",
        format: "meaning-prefix",
        chars: 0..=500,
        normalize: |raw| raw,
        accept: is_text,
        read: as_str,
        typescript: (type = "string"),
    }
}

fn is_text(text: &str) -> bool {
    text.chars().all(|c| c == '\n' || !c.is_control())
}

/// A model over a connection of the assistant that reads the pages, or that was tried for that.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct MeaningModel {
    pub connection_id: AiConnectionId,
    pub connection_name: AiConnectionName,
    pub model: AiModelName,
    /// Where the text of the pages goes, and whatever somebody searches for.
    pub destination: AiDestination,
    pub numbers: MeaningNumbers,
    /// What stands in front of every question.
    pub before_question: MeaningPrefix,
    /// What stands in front of every piece of a page.
    pub before_page: MeaningPrefix,
    /// Questions in other languages than English have shown pages that have nothing to do with them.
    pub english_alone: bool,
}

/// How far the reading is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum MeaningReading {
    /// `ZETTEL_MEANING` is `off`.
    Off,
    /// There is no model on this server, and none was chosen. Search finds words only.
    NoModel,
    /// The model is being opened.
    Beginning,
    /// It has read so much of all pages that it may read.
    Reading {
        percent: u8,
        /// The model that was there before answers until this one has read all of a workspace.
        one_before_answers: bool,
    },
    Ready,
}

/// Why the model that was chosen does not answer as it did when it was tried.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "why", rename_all = "snake_case")]
pub enum MeaningProblem {
    Provider {
        failure: AiFailure,
    },
    /// The key of the connection was stored with another `ZETTEL_SECRET_KEY`.
    KeyUnreadable,
    /// What is stored as the address of the connection is none.
    NoAddress,
    /// It gives so many numbers for a text now.
    OtherNumbers {
        numbers: u32,
    },
    /// Another model answers under the same name.
    OtherModel,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct MeaningTrouble {
    /// When it was asked the last time.
    pub at: Timestamp,
    pub problem: MeaningProblem,
}

/// What came of trying a model. The server forgets it when it starts anew.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum MeaningTrial {
    Never,
    Running {
        connection_id: AiConnectionId,
        model: AiModelName,
    },
    /// It can be chosen.
    Fit {
        fit: Box<MeaningFit>,
        /// The same model with fewer numbers, if it can be asked for that, and with the first no search would compare all pages
        /// of this server.
        fewer: Option<Box<MeaningFit>>,
        /// What the model that comes with the server has found, to compare them.
        built_in_found: MeaningFound,
    },
    Unfit {
        connection_id: AiConnectionId,
        model: AiModelName,
        reason: MeaningUnfit,
    },
}

/// A model that can be chosen, with so many numbers for a text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct MeaningFit {
    pub id: MeaningTrialId,
    pub model: MeaningModel,
    pub found: MeaningFound,
    /// Where the words in front of a question and of a page come from, which are in `model`.
    pub words: MeaningWords,
    /// About how long it takes to read all pages of this server that it may read and has not read yet.
    pub minutes: u32,
    /// About how many pages one search compares, the last edited first: the more numbers, the fewer fit into the memory.
    pub pages_compared: u32,
    /// Whether these are all pages of every workspace.
    pub compares_all: bool,
}

/// Where the words in front of a text come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum MeaningWords {
    /// The name of the model says what it wants.
    Known,
    /// They are those of the request.
    Entered,
    /// Nobody here knows this model. It was tried without any words, and with those of every known model: these, or none, have found
    /// the most.
    Tried,
}

/// What a model has found with made-up questions about made-up pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct MeaningFound {
    /// So many of `answered` questions have found the page that answers them.
    pub right: u32,
    pub answered: u32,
    /// So many of `unanswered` questions that no page answers have shown a page all the same.
    pub wrong: u32,
    pub unanswered: u32,
    /// The same of questions in other languages than English.
    pub wrong_in_others: u32,
    pub unanswered_in_others: u32,
}

/// Why a model is of no use for this.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "why", rename_all = "snake_case")]
pub enum MeaningUnfit {
    /// It did not answer.
    Problem { problem: MeaningProblem },
    /// It gives so many numbers for a text, which is too few or too many, or not as many as it was asked for.
    Numbers { numbers: u32 },
    /// It leaves out the end of a text of a few lines, without a word about it.
    ReadsTooLittle,
    /// What answers a question is no nearer to it than anything else, or its numbers mean nothing.
    TellsNothingApart,
    /// Too few of `of` made-up questions have found the page that answers them.
    TooFewRight { right: u32, of: u32 },
}

/// The model that reads the pages for search by meaning, for an admin of the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct MeaningOverview {
    pub reading: MeaningReading,
    /// `null`: the one that comes with the server, with which nothing leaves it, or none where `reading` is `off`.
    pub model: Option<MeaningModel>,
    /// Why it does not answer at the moment. `null` if it does, as far as anybody knows.
    pub trouble: Option<MeaningTrouble>,
    /// `false` where `ZETTEL_AI` is `off`: then the one that comes with the server reads, whatever was chosen.
    pub others_allowed: bool,
    pub trial: MeaningTrial,
}

/// A model to try. It gets made-up text, and nothing of any page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct MeaningTrialInput {
    pub connection_id: AiConnectionId,
    pub model: AiModelName,
    /// How many numbers it is asked for. Left out, it gives as many as it does by itself: few models can be asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub numbers: Option<MeaningNumbers>,
    /// What stands in front of every question. Left out, it is what is known of this model, or nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub before_question: Option<MeaningPrefix>,
    /// The same in front of every piece of a page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub before_page: Option<MeaningPrefix>,
}

/// Who reads the pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum MeaningReader {
    /// The model that comes with the server.
    BuiltIn,
    /// The one that was tried last, and is of use.
    Tried,
}

/// Which model reads the pages from now on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct MeaningModelInput {
    pub reader: MeaningReader,
    /// For `tried`, the trial whose result somebody has seen: if another model was tried since, or the connection was changed,
    /// nothing is chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub trial_id: Option<MeaningTrialId>,
    /// For `tried`, where the text goes, as it was shown to whoever says yes: `origin` of the destination.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub origin: Option<AiAddress>,
}

/// What [`MeaningModelInput`] means.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MeaningChoice {
    BuiltIn,
    Tried {
        trial_id: MeaningTrialId,
        origin: AiAddress,
    },
}

impl TryFrom<MeaningModelInput> for MeaningChoice {
    type Error = WrongField;

    fn try_from(input: MeaningModelInput) -> Result<Self, WrongField> {
        let wrong = |field, message| Err(WrongField { field, message });
        match (input.reader, input.trial_id, input.origin) {
            (MeaningReader::BuiltIn, None, None) => Ok(Self::BuiltIn),
            (MeaningReader::BuiltIn, Some(_), _) => wrong(
                "trial_id",
                "leave it out: nobody has to try the model that comes with the server",
            ),
            (MeaningReader::BuiltIn, None, Some(_)) => wrong(
                "origin",
                "leave it out: with the model that comes with the server nothing goes anywhere",
            ),
            (MeaningReader::Tried, Some(trial_id), Some(origin)) => {
                Ok(Self::Tried { trial_id, origin })
            }
            (MeaningReader::Tried, None, _) => {
                wrong("trial_id", "say which trial has found the model")
            }
            (MeaningReader::Tried, Some(_), None) => {
                wrong("origin", "say where the text goes, as the trial has it")
            }
        }
    }
}

/// Where the text of the pages goes for search by meaning. It is for everybody in a workspace, because it is their text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "read_by", rename_all = "snake_case")]
pub enum MeaningInfo {
    /// Search finds words only.
    Nobody,
    /// A model on this server reads the pages, and nothing leaves it.
    ThisServer,
    /// The text of every page that is in a space that is open to the assistant goes there, with what people say about it, and so
    /// does whatever anybody searches for.
    AnotherComputer {
        destination: AiDestination,
        model: AiModelName,
    },
    /// The same for a guest, who is not told which one.
    AnotherComputerUntold,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    MeaningOverview::export_all(config)?;
    MeaningTrialInput::export_all(config)?;
    MeaningModelInput::export_all(config)?;
    MeaningInfo::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn whoever_chooses_says_what_they_have_seen() {
        let trial_id = MeaningTrialId::generate();
        let read = |body: Value| {
            let input: MeaningModelInput = serde_json::from_value(body).unwrap();
            MeaningChoice::try_from(input).map_err(|wrong| wrong.field)
        };
        let built_in = read(json!({ "reader": "built_in" }));
        assert_eq!(built_in, Ok(MeaningChoice::BuiltIn));
        let there = "http://192.168.1.20:11434";
        let tried = read(json!({ "reader": "tried", "trial_id": trial_id, "origin": there }));
        let origin = AiAddress::try_from(there.to_owned()).unwrap();
        assert_eq!(tried, Ok(MeaningChoice::Tried { trial_id, origin }));
        for (wrong, field) in [
            (json!({ "reader": "tried" }), "trial_id"),
            (json!({ "reader": "tried", "trial_id": trial_id }), "origin"),
            (
                json!({ "reader": "built_in", "trial_id": trial_id }),
                "trial_id",
            ),
            (json!({ "reader": "built_in", "origin": there }), "origin"),
        ] {
            assert_eq!(read(wrong), Err(field));
        }
    }

    #[test]
    fn what_stands_in_front_is_sent_as_it_is() {
        for (raw, is_one) in [
            ("search_query: ", true),
            ("Instruct: this\nQuery:", true),
            ("", true),
            ("a\u{1b}[31m", false),
        ] {
            let read = MeaningPrefix::try_from(raw.to_owned());
            assert_eq!(
                read.as_ref().ok().map(MeaningPrefix::as_str),
                is_one.then_some(raw)
            );
        }
    }
}
