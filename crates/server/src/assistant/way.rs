//! The one place that makes a way to a provider ([`Endpoint`]), and what somebody has to show for it.
//!
//! There are two reasons to send something, and each is a [`Reason`]: a question that somebody has asked, with the
//! go-ahead of the database for this one call ([`MaySend`]), which nobody gets for a person who has not agreed; and a
//! check that an admin of the server has asked for, which sends made-up text. For both the switch of the server has to
//! be on ([`AiOn`]). A test reads the sources for another place that makes such a way.

use zettel_ai::{Address, Broken, Endpoint, Protocol};
use zettel_api::{AiAddress, AiConnectionId, AiProvider, ApiErrorCode};
use zettel_db::Refusal;
use zettel_db::assistant::{MaySend, SealedKey, StoredConnection};

use super::Assistant;
use super::vault::{self, Purpose};
use crate::app_error::AppError;
use crate::{Ai, AppState};

const AI_IS_OFF: Refusal = Refusal::new(
    ApiErrorCode::Forbidden,
    "AI is turned off on this server (ZETTEL_AI)",
);

/// AI is turned on on this server, which does not change while it runs. Only [`on`] makes one.
#[derive(Debug, Clone, Copy)]
pub(super) struct AiOn(());

/// Refuses whatever sends something to a provider, or leads there, where the admin of the server has turned AI off. What
/// takes something away is still possible.
pub(super) fn on(state: &AppState) -> Result<AiOn, AppError> {
    match state.config().ai {
        Ai::On => Ok(AiOn(())),
        Ai::Off => Err(AI_IS_OFF.into()),
    }
}

/// Why something is sent.
#[derive(Debug, Clone, Copy)]
pub(super) enum Reason<'a> {
    Question(&'a MaySend),
    /// The database gives a connection to an admin of the server and to nobody else.
    Check(&'a StoredConnection),
}

/// A connection, as much of it as is needed to go there.
struct Way<'a> {
    connection: AiConnectionId,
    provider: AiProvider,
    address: &'a AiAddress,
    origin: &'a AiAddress,
    key: Option<&'a SealedKey>,
}

impl<'a> From<Reason<'a>> for Way<'a> {
    fn from(why: Reason<'a>) -> Self {
        match why {
            Reason::Question(may) => {
                let to = may.to();
                Self {
                    connection: to.connection(),
                    provider: to.provider(),
                    address: to.address(),
                    origin: to.origin(),
                    key: to.key(),
                }
            }
            Reason::Check(stored) => Self {
                connection: stored.id,
                provider: stored.provider,
                address: &stored.address,
                origin: &stored.origin,
                key: stored.key.as_ref(),
            },
        }
    }
}

/// Why there is no way.
#[derive(Debug)]
pub(super) enum NoWay {
    /// The key was sealed with another secret key than the server has now.
    KeyClosed,
    /// What is stored is no address by now.
    NoAddress(String),
    Broken(Broken),
}

/// Sends nothing yet.
pub(super) fn to_provider(
    assistant: &Assistant,
    AiOn(()): AiOn,
    why: Reason<'_>,
) -> Result<Endpoint, NoWay> {
    let way = Way::from(why);
    let key = match way.key {
        None => None,
        Some(sealed) => {
            let purpose = Purpose {
                connection: way.connection,
                provider: way.provider,
                origin: way.origin.as_str(),
            };
            let vault = assistant.vault.as_ref().ok_or(NoWay::KeyClosed)?;
            Some(vault::open(vault, sealed, purpose).ok_or(NoWay::KeyClosed)?)
        }
    };
    let address = Address::parse(way.address.as_str());
    let address = address.map_err(|error| NoWay::NoAddress(error.to_string()))?;
    let protocol = match way.provider {
        AiProvider::Claude => Protocol::Claude,
        AiProvider::Compatible => Protocol::Compatible,
    };
    Endpoint::new(protocol, &address, key).map_err(NoWay::Broken)
}
