//! Which model reads the pages for search by meaning, as an admin of the server chooses it, and where the text of the pages
//! goes for that, as everybody can read it.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::blocks::small_number;
use crate::text::wire_text;
use crate::{
    AiConnectionId, AiConnectionName, AiDestination, AiFailure, AiModelName, Timestamp, WrongField,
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
        model: MeaningModel,
        found: MeaningFound,
        /// The same of the model that comes with the server, to compare the two.
        built_in_found: MeaningFound,
        /// Nobody here knows what this model wants in front of a text, and nobody has said it: it was tried without.
        prefixes_unknown: bool,
        /// About how long it takes to read all pages of this server that it may read and has not read yet.
        minutes: u32,
    },
    Unfit {
        connection_id: AiConnectionId,
        model: AiModelName,
        reason: MeaningUnfit,
    },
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
    /// `null`: the one that comes with the server, with which nothing leaves it.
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
    /// For `tried`, the connection of the model that was tried: if somebody has tried another one since, nothing is chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub connection_id: Option<AiConnectionId>,
    /// For `tried`, the name of that model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub model: Option<AiModelName>,
}

/// What [`MeaningModelInput`] means.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MeaningChoice {
    BuiltIn,
    Tried {
        connection_id: AiConnectionId,
        model: AiModelName,
    },
}

impl TryFrom<MeaningModelInput> for MeaningChoice {
    type Error = WrongField;

    fn try_from(input: MeaningModelInput) -> Result<Self, WrongField> {
        let wrong = |field, message| Err(WrongField { field, message });
        match (input.reader, input.connection_id, input.model) {
            (MeaningReader::BuiltIn, None, None) => Ok(Self::BuiltIn),
            (MeaningReader::BuiltIn, Some(_), _) => wrong(
                "connection_id",
                "leave it out: the model that comes with the server has no connection",
            ),
            (MeaningReader::BuiltIn, None, Some(_)) => wrong(
                "model",
                "leave it out: there is one model that comes with the server",
            ),
            (MeaningReader::Tried, Some(connection_id), Some(model)) => Ok(Self::Tried {
                connection_id,
                model,
            }),
            (MeaningReader::Tried, None, _) => wrong(
                "connection_id",
                "say the connection of the model that was tried",
            ),
            (MeaningReader::Tried, Some(_), None) => {
                wrong("model", "say the name of the model that was tried")
            }
        }
    }
}

/// Where the text of the pages goes for search by meaning. It is for everybody in a workspace, because it is their text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct MeaningInfo {
    /// Whether any model reads the pages.
    pub is_on: bool,
    /// Where the text of every page goes that is in a space that is open to the assistant, and whatever anybody searches for.
    /// `null`: nowhere.
    pub destination: Option<AiDestination>,
    /// The model there.
    pub model: Option<AiModelName>,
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
        let id = AiConnectionId(uuid::Uuid::nil());
        let read = |body: Value| {
            let input: MeaningModelInput = serde_json::from_value(body).unwrap();
            MeaningChoice::try_from(input).map_err(|wrong| wrong.field)
        };
        assert_eq!(
            read(json!({ "reader": "built_in" })),
            Ok(MeaningChoice::BuiltIn)
        );
        let tried = json!({ "reader": "tried", "connection_id": id, "model": "one" });
        let model = AiModelName::try_from("one".to_owned()).unwrap();
        let connection_id = id;
        let chosen = MeaningChoice::Tried {
            connection_id,
            model,
        };
        assert_eq!(read(tried), Ok(chosen));
        for (wrong, field) in [
            (json!({ "reader": "tried" }), "connection_id"),
            (json!({ "reader": "tried", "connection_id": id }), "model"),
            (
                json!({ "reader": "built_in", "connection_id": id }),
                "connection_id",
            ),
            (json!({ "reader": "built_in", "model": "one" }), "model"),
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
