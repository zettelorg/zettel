//! The assistant: the connections of the server to providers of language models, what a workspace uses of them, who
//! has agreed, and the conversations that each member keeps with it. Nobody can ask it anything yet.
//!
//! What goes to a provider so far is a greeting and a made-up text, when an admin of the server checks a connection.
//!
//! Only that admin enters an address. The server connects to it from its own network, so whoever enters one can have
//! the server reach what they cannot.

mod answer;
mod checks;
mod connections;
mod conversations;
mod vault;
mod workspace;

use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use zettel_db::assistant::KeyOfConnection;

pub use vault::SecretKey;

use self::checks::Checks;
use self::vault::Vault;
use crate::AppState;

/// What the handlers share.
#[derive(Debug)]
pub(crate) struct Assistant {
    /// `None` without `ZETTEL_SECRET_KEY`: no key can be stored or read.
    vault: Option<Vault>,
    checks: Checks,
}

impl Assistant {
    pub(crate) fn new(secret_key: Option<&SecretKey>) -> Self {
        Self {
            vault: secret_key.map(Vault::new),
            checks: Checks::default(),
        }
    }
}

/// Whether `secret_key` opens a key as it is stored: what `zettel verify` asks of each one.
pub(crate) fn opens(secret_key: &SecretKey, stored: &KeyOfConnection) -> bool {
    let vault = Vault::new(secret_key);
    vault.open(&stored.key, stored.into()).is_some()
}

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(connections::get_assistant_overview))
        .routes(routes!(connections::add_assistant_connection))
        .routes(routes!(
            connections::change_assistant_connection,
            connections::delete_assistant_connection
        ))
        .routes(routes!(connections::start_assistant_check))
        .routes(routes!(workspace::get_assistant))
        .routes(routes!(
            workspace::confirm_assistant,
            workspace::drop_assistant_agreement
        ))
        .routes(routes!(
            workspace::get_assistant_settings,
            workspace::set_assistant_settings
        ))
        .routes(routes!(workspace::set_space_assistant))
        .routes(routes!(
            conversations::list_assistant_conversations,
            conversations::create_assistant_conversation
        ))
        .routes(routes!(
            conversations::get_assistant_conversation,
            conversations::rename_assistant_conversation,
            conversations::delete_assistant_conversation
        ))
}
