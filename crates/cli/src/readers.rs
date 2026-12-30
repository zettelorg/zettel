//! What a command does if other people could see a page afterwards. The server moves it without a word, because a program
//! says what it wants in one call. A person who types a command may not know who reads what there. So if they have said
//! nothing about it, the server is told to ask, and what it asks goes on to them.

use clap::ArgMatches;
use zettel_api::ApiErrorCode;
use zettel_ops::{Operation, Schemas};

use crate::arguments::{YES, flags};
use crate::body::Draft;
use crate::client::{ClientError, Code};
use crate::terminal;
use crate::tree::{Asks, asks};

/// The field of a body that says whether such a change is fine, and its two words.
pub(crate) const ACCESS_CHANGE: &str = "access_change";
const ASK: &str = "ask";
const ACCEPT: &str = "accept";

/// What the question says is about to happen.
pub(crate) const WHAT: &str = "This changes who can see the page.";

/// Whether there is still something to ask about the readers of a page.
pub(crate) enum Readers {
    /// The command changes none, or somebody has said already whether it may.
    Settled,
    /// Nobody has. This is the request with their yes.
    Open(Draft),
}

impl Readers {
    /// Puts into `draft` what was said about it: with a flag or in the body, with `--yes`, or nothing.
    pub(crate) fn of(
        schemas: &Schemas,
        operation: &Operation,
        matches: &ArgMatches,
        draft: &mut Draft,
    ) -> Self {
        match asks(schemas, operation) {
            Asks::AboutReaders if !draft.says(ACCESS_CHANGE) => {}
            Asks::AboutReaders | Asks::First | Asks::Never => return Self::Settled,
        }
        let mut agreed = draft.clone();
        agreed.say(ACCESS_CHANGE, ACCEPT);
        if matches.get_flag(YES) {
            *draft = agreed;
            return Self::Settled;
        }
        draft.say(ACCESS_CHANGE, ASK);
        Self::Open(agreed)
    }

    /// The request to send after a yes, if this is the server's question and there is somebody to answer it. It is asked
    /// once: with their yes the server has nothing more to ask.
    pub(crate) fn asked(&mut self, error: &ClientError) -> Option<Draft> {
        let ClientError::Refused(refusal) = error else {
            return None;
        };
        if refusal.code != Code::Known(ApiErrorCode::AccessWouldChange) || !terminal::is_there() {
            return None;
        }
        match std::mem::replace(self, Self::Settled) {
            Self::Settled => None,
            Self::Open(agreed) => Some(agreed),
        }
    }
}

/// Whether the body of this route says something about it.
pub(crate) fn may_change(schemas: &Schemas, operation: &Operation) -> bool {
    let flags = flags(schemas, &operation.body);
    flags.iter().any(|flag| flag.path == ACCESS_CHANGE)
}
