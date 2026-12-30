//! What came with a request, and how far that goes.

use zettel_api::{AccessLevel, TokenScope};

use crate::Refusal;
use crate::refusals::scope_is_enough;

/// How far the credential of a request goes, whatever the person behind it may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Authority {
    /// A person at a browser, who may do all they may do.
    Session,
    /// A program, with the scope of its API token.
    Token(TokenScope),
    /// The assistant of the server, which looks something up for the person who asked it. It reads, and
    /// nothing else: `Scope::may_write` says so to whatever would write.
    Assistant,
}

impl Authority {
    /// The highest level that it allows on any page.
    pub(crate) fn ceiling(self) -> AccessLevel {
        match self {
            Self::Token(TokenScope::Read) | Self::Assistant => AccessLevel::View,
            Self::Token(TokenScope::Write) => AccessLevel::Edit,
            Self::Session | Self::Token(TokenScope::Full | TokenScope::Admin) => AccessLevel::Full,
        }
    }

    /// Whether it goes as far as a token with the scope `needs`. A person at a browser is held back by their role alone.
    ///
    /// # Errors
    ///
    /// What whoever has it is told, with the scope that would do.
    pub fn reaches(self, needs: TokenScope) -> Result<(), Refusal> {
        match (self, needs) {
            (Self::Session, _) | (Self::Assistant, TokenScope::Read) => Ok(()),
            (Self::Token(has), needs) => scope_is_enough(needs, has),
            (Self::Assistant, TokenScope::Write | TokenScope::Full | TokenScope::Admin) => {
                Err(Refusal::ASSISTANT_ONLY_READS)
            }
        }
    }

    /// Whether a person at a browser asks.
    ///
    /// # Errors
    ///
    /// [`Refusal::TAKES_A_PERSON`] or [`Refusal::ASSISTANT_ONLY_READS`].
    pub fn is_a_person(self) -> Result<(), Refusal> {
        match self {
            Self::Session => Ok(()),
            Self::Token(_) => Err(Refusal::TAKES_A_PERSON),
            Self::Assistant => Err(Refusal::ASSISTANT_ONLY_READS),
        }
    }
}
