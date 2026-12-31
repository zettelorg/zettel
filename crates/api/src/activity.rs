//! What programs did with API tokens, for whoever made those tokens. Nobody else sees it, admins included: a
//! line would tell them that a private page exists.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::parts::wire_list;
use crate::words::words;
use crate::{
    ApiErrorCode, ApiTokenId, ChangeRows, Day, PageWas, ParentRef, Timestamp, TokenActivityId,
    TokenName,
};

/// How a program reached the server: `rest` for a script or the command line, `mcp` for an AI client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum TokenVia {
    Rest,
    Mcp,
}

words! { TokenVia { Rest = "rest", Mcp = "mcp" } }

/// What became of a change that a program asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ActivityOutcome {
    Done,
    Refused {
        code: ApiErrorCode,
    },
    /// It was begun. The program left before it had its answer, or the server stopped, so it may have been
    /// done or not.
    Unknown,
}

/// Something that a program changed, or tried to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct TokenActivity {
    pub id: TokenActivityId,
    pub at: Timestamp,
    pub token_id: ApiTokenId,
    /// What the token was called then. It may be gone.
    pub token_name: TokenName,
    pub via: TokenVia,
    /// The operation, as it is called in the description of the API: `move_page`.
    pub operation: String,
    /// The id of what it is about: a page, a group, an account and so on, which is why it has no id type
    /// of its own.
    pub subject: Option<String>,
    /// How many pages it is about, if it is more than one, also for what was not made: `subject` is `null` then. `null`
    /// for everything else, and for what the token was not let in for.
    pub page_count: Option<u32>,
    /// Where a page was before it was moved; `null` for everything else, and for a place that is gone or
    /// that the reader cannot see.
    pub moved_from: Option<ParentRef>,
    /// What a page was called and its icon, before its title, its icon or its other names were changed: what the change
    /// made another one, with what it made of it as `expected_titles`, `expected_icon` and `expected_other_names`. `null` for everything else, for a page that is gone or that the reader cannot see, and for a
    /// change from before this was written down.
    pub was: Option<PageWas>,
    /// What pages had of their properties before the change, as `change_rows` takes it, with what the change made of it as
    /// `expected`: only pages that the reader can open, and none if it was more than 100,000 characters. Left out for everything
    /// else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub values_were: Option<ChangeRows>,
    pub outcome: ActivityOutcome,
    /// How often, for a change that the token or the role of its owner did not allow: the refusals of one
    /// hour that are alike are one entry. Then `subject` is `null` unless it was the same every time. 1 for
    /// everything else.
    pub attempts: u32,
}

wire_list! {
    /// What programs did, newest first. It is kept for 90 days.
    TokenActivityPage of TokenActivity, after TokenActivityId, at most 100
}

/// How much one token read on one day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct TokenReads {
    pub token_id: ApiTokenId,
    pub token_name: TokenName,
    pub day: Day,
    /// How often it got the text of a page or a file. The same page twice counts twice.
    pub pages: u32,
    /// How often it searched.
    pub searches: u32,
}

wire_list! {
    /// How much the tokens of the caller read, one line for each token and day.
    TokenReadsList of TokenReads, whole
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    TokenActivityPage::export_all(config)?;
    TokenReadsList::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_outcome_says_the_code_only_when_there_is_one() {
        let code = ApiErrorCode::NotFound;
        for (outcome, expected) in [
            (ActivityOutcome::Done, json!({ "kind": "done" })),
            (
                ActivityOutcome::Refused { code },
                json!({ "kind": "refused", "code": "not_found" }),
            ),
            (ActivityOutcome::Unknown, json!({ "kind": "unknown" })),
        ] {
            assert_eq!(serde_json::to_value(outcome).unwrap(), expected);
        }
    }
}
