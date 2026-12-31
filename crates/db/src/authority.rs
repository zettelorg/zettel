//! What came with a request, and how far that goes.

use zettel_api::{AccessLevel, TokenPower, TokenScope};

use crate::Refusal;
use crate::refusals::{scope_is_enough, scope_is_enough_there};

/// How far the credential of a request goes, whatever the person behind it may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Authority {
    /// A person at a browser, who may do all they may do.
    Session,
    /// A program, with the scope of its API token.
    Token(TokenScope),
    /// An AI client, with a token that lets those only read, whatever its scope: [`TokenPower::HeldToReading`].
    HeldToReading,
    /// The assistant of the server, which looks something up for the person who asked it. It reads, and
    /// nothing else: `Scope::may_write` says so to whatever would write.
    Assistant,
}

impl From<TokenPower> for Authority {
    fn from(power: TokenPower) -> Self {
        match power {
            TokenPower::OfScope(scope) => Self::Token(scope),
            TokenPower::HeldToReading => Self::HeldToReading,
        }
    }
}

impl Authority {
    /// The highest level that it allows on any page.
    pub(crate) fn ceiling(self) -> AccessLevel {
        match self {
            Self::Token(TokenScope::Read) | Self::HeldToReading | Self::Assistant => {
                AccessLevel::View
            }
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
        self.compared(needs, scope_is_enough)
    }

    /// Whether it goes as far as `need` on a page or a space, for somebody who does not get that far there. If it does, their
    /// own access is what holds them back; if not, that can be so as well.
    ///
    /// # Errors
    ///
    /// As for [`Authority::reaches`], and a token is told that another one may not be enough.
    pub(crate) fn reaches_there(self, need: AccessLevel) -> Result<(), Refusal> {
        let needs = match need {
            AccessLevel::View => TokenScope::Read,
            AccessLevel::Comment | AccessLevel::Edit => TokenScope::Write,
            AccessLevel::Full => TokenScope::Full,
        };
        self.compared(needs, scope_is_enough_there)
    }

    fn compared(
        self,
        needs: TokenScope,
        of_token: fn(TokenScope, TokenScope) -> Result<(), Refusal>,
    ) -> Result<(), Refusal> {
        match (self, needs) {
            (Self::Session, _) | (Self::HeldToReading | Self::Assistant, TokenScope::Read) => {
                Ok(())
            }
            (Self::Token(has), needs) => of_token(needs, has),
            (Self::HeldToReading, TokenScope::Write | TokenScope::Full | TokenScope::Admin) => {
                Err(Refusal::HELD_TO_READING)
            }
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
            Self::Token(_) | Self::HeldToReading => Err(Refusal::TAKES_A_PERSON),
            Self::Assistant => Err(Refusal::ASSISTANT_ONLY_READS),
        }
    }
}
