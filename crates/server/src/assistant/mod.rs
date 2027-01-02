//! The assistant: the connections of the server to providers of language models, what a workspace uses of them, who
//! has agreed, and the conversations that each member keeps with it.
//!
//! Something goes to a provider at three moments and no other: a greeting and a made-up text when an admin of the server
//! checks a connection (`checks.rs`), a question when somebody asks it, with what the assistant reads for it
//! (`run.rs`), and a text that somebody has marked when they ask for help with it (`help.rs`).
//!
//! Only that admin enters an address. The server connects to it from its own network, so whoever enters one can have
//! the server reach what they cannot.

mod answer;
mod ask;
mod ask_tool;
mod call;
pub(crate) mod checks;
pub(crate) mod connections;
mod conversations;
mod course;
mod help;
mod inside;
mod live;
mod look;
mod rows;
mod run;
mod said;
mod talk;
mod texts;
mod titles;
mod totals;
mod turns;
mod values;
pub(crate) mod vault;
pub(crate) mod way;
mod wording;
mod workspace;

use std::sync::Arc;

use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use tokio::sync::Semaphore;
use zettel_api::TextHelpState;
use zettel_db::assistant::KeyOfConnection;

pub(crate) use self::inside::around;

use self::checks::Checks;
use self::help::Standing;
use self::live::{AllLive, LiveTurns};
use crate::AppState;
use crate::vault::{SecretKeys, Vault};

/// What the handlers share.
#[derive(Debug)]
pub(crate) struct Assistant {
    /// `None` without `ZETTEL_SECRET_KEY`: no key can be stored or read.
    vault: Option<Vault>,
    checks: Checks,
    live: Arc<LiveTurns>,
    /// Help with texts that is being written, or was just now.
    helps: Arc<AllLive<Standing>>,
    /// How many questions are answered and texts are written at a time. The others wait.
    places: Semaphore,
}

/// Each keeps what it has read in memory, up to a few hundred thousand characters.
const ANSWERED_AT_ONCE: usize = 32;

impl Assistant {
    pub(crate) fn new(secret_key: Option<&SecretKeys>) -> Self {
        Self {
            vault: secret_key.map(Vault::new),
            checks: Checks::default(),
            live: Arc::default(),
            helps: Arc::default(),
            places: Semaphore::new(ANSWERED_AT_ONCE),
        }
    }

    pub(crate) fn is_at_work(&self) -> bool {
        // Help that has ended stays there for whoever asked to read it.
        let is_written = |help: &Standing| help.state == TextHelpState::Running;
        self.live.has(|_turn| true) || self.helps.has(is_written) || self.checks.is_any_running()
    }

    pub(crate) fn with_places(self, places: usize) -> Self {
        let places = Semaphore::new(places);
        Self { places, ..self }
    }
}

/// Whether `secret_key` opens a key as it is stored: what `zettel verify` asks of each one.
pub(crate) fn opens(secret_key: &SecretKeys, stored: &KeyOfConnection) -> bool {
    let vault = Vault::new(secret_key);
    vault::open(&vault, &stored.key, stored.into()).is_some()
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
        .routes(routes!(turns::start_assistant_turn))
        .routes(routes!(turns::get_assistant_turn))
        .routes(routes!(turns::cancel_assistant_turn))
        .routes(routes!(texts::start_text_help))
        .routes(routes!(texts::get_text_help))
        .routes(routes!(texts::cancel_text_help))
}
