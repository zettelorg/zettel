//! The one place that makes a way to a provider ([`Endpoint`]), and what somebody has to show for it.
//!
//! There are three reasons to send something, and each is a [`Reason`]: a question that somebody has asked, with the
//! go-ahead of the database for this one call ([`MaySend`]), which nobody gets for a person who has not agreed; a
//! check that an admin of the server has asked for, which sends made-up text; and the pages themselves, for search by meaning,
//! with the model that an admin of the server has chosen for that ([`ModelOfPages`], which the database alone makes). For all of
//! them the switch of the server has to be on ([`AiOn`]). A test reads the sources for another place that makes such a way.

use std::sync::Arc;

use zettel_ai::{Address, Broken, Endpoint, Protocol};
use zettel_api::{AiAddress, AiConnectionId, AiProvider, ApiErrorCode};
use zettel_db::Refusal;
use zettel_db::assistant::{MaySend, SealedKey, StoredConnection};
use zettel_db::meaning::ModelOfPages;

use super::vault::{self, Purpose};
use crate::app_error::AppError;
use crate::vault::Vault;
use crate::{Ai, AppState, Config};

const AI_IS_OFF: Refusal = Refusal::new(
    ApiErrorCode::Forbidden,
    "AI is turned off on this server (ZETTEL_AI)",
);

/// AI is turned on on this server, which does not change while it runs. Only [`is_on`] makes one.
#[derive(Debug, Clone, Copy)]
pub(crate) struct AiOn(());

/// Refuses whatever sends something to a provider, or leads there, where the admin of the server has turned AI off. What
/// takes something away is still possible.
pub(crate) fn on(state: &AppState) -> Result<AiOn, AppError> {
    is_on(state.config()).ok_or_else(|| AI_IS_OFF.into())
}

fn is_on(config: &Config) -> Option<AiOn> {
    match config.ai {
        Ai::On => Some(AiOn(())),
        Ai::Off => None,
    }
}

/// Why something is sent.
#[derive(Debug, Clone, Copy)]
pub(super) enum Reason<'a> {
    Question(&'a MaySend),
    /// The database gives a connection to an admin of the server and to nobody else.
    Check(&'a StoredConnection),
    Pages(&'a ModelOfPages),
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
            Reason::Check(stored) => stored.into(),
            Reason::Pages(model) => (&model.connection).into(),
        }
    }
}

impl<'a> From<&'a StoredConnection> for Way<'a> {
    fn from(stored: &'a StoredConnection) -> Self {
        Self {
            connection: stored.id,
            provider: stored.provider,
            address: &stored.address,
            origin: &stored.origin,
            key: stored.key.as_ref(),
        }
    }
}

/// Why there is no way.
#[derive(Debug)]
pub(crate) enum NoWay {
    /// The key was sealed with another secret key than the server has now.
    KeyClosed,
    /// What is stored is no address by now.
    NoAddress(String),
    Broken(Broken),
}

/// The ways to the models that read pages for search by meaning. There is none of this where AI is turned off.
#[derive(Debug, Clone)]
pub(crate) struct WaysForPages {
    on: AiOn,
    vault: Option<Arc<Vault>>,
}

impl WaysForPages {
    #[must_use]
    pub(crate) fn of(config: &Config) -> Option<Self> {
        let vault = config.secret_key.as_ref().map(Vault::new).map(Arc::new);
        is_on(config).map(|on| Self { on, vault })
    }

    /// For the text of pages and what people search for.
    pub(crate) fn to_model(&self, model: &ModelOfPages) -> Result<Endpoint, NoWay> {
        to_provider(self.vault.as_deref(), self.on, Reason::Pages(model))
    }

    /// For the made-up text with which an admin of the server tries a model.
    pub(crate) fn to_try(&self, connection: &StoredConnection) -> Result<Endpoint, NoWay> {
        to_provider(self.vault.as_deref(), self.on, Reason::Check(connection))
    }
}

/// Sends nothing yet.
pub(super) fn to_provider(
    vault: Option<&Vault>,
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
            let vault = vault.ok_or(NoWay::KeyClosed)?;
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
