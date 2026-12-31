//! How a question to the assistant ends, and what its row says of that. `turns.rs` stores it.

use sqlx::types::time::OffsetDateTime;
use zettel_api::{AiTurnFailure, AiTurnState, Timestamp};

use super::usage::{Limit, NoRoom};

/// How a turn ends. Every statement that ends one writes what this says, and nothing else does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnEnd {
    Done,
    Stopped,
    CutOff,
    Declined,
    /// `limit` says which of the two limits of a day it was, for the log of the server. It is not stored.
    OverLimit {
        resets_at: Timestamp,
        limit: Limit,
    },
    Failed {
        why: AiTurnFailure,
    },
    /// Nobody ended it: its server stopped, or it was `running` for longer than a turn may be.
    Interrupted,
}

impl From<TurnEnd> for AiTurnState {
    fn from(end: TurnEnd) -> Self {
        match end {
            TurnEnd::Done => Self::Done,
            TurnEnd::Stopped => Self::Stopped,
            TurnEnd::CutOff => Self::CutOff,
            TurnEnd::Declined => Self::Declined,
            TurnEnd::OverLimit { resets_at, .. } => Self::OverLimit { resets_at },
            TurnEnd::Failed { why } => Self::Failed { why },
            TurnEnd::Interrupted => Self::Interrupted,
        }
    }
}

/// What the row of a turn says of its end: `state`, `failure` and `resets_at`.
type EndColumns = (&'static str, Option<&'static str>, Option<OffsetDateTime>);

impl TurnEnd {
    pub(super) fn columns(self) -> EndColumns {
        let state = AiTurnState::from(self).word();
        match self {
            Self::Failed { why } => (state, Some(why.as_str()), None),
            Self::OverLimit { resets_at, .. } => (state, None, Some(resets_at.into())),
            Self::Done | Self::Stopped | Self::CutOff | Self::Declined | Self::Interrupted => {
                (state, None, None)
            }
        }
    }
}

impl From<NoRoom> for TurnEnd {
    fn from(no_room: NoRoom) -> Self {
        match no_room {
            NoRoom::Today { limit, resets_at } => Self::OverLimit { resets_at, limit },
            // What the call would send is more than a day allows. Tomorrow it is no less.
            NoRoom::Never { .. } => Self::Failed {
                why: AiTurnFailure::LimitTooSmall,
            },
        }
    }
}
