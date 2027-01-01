//! The provider, as the handlers use it.

use std::time::Duration;

use tokio::sync::Notify;
use zettel_api::ProviderKey;
use zettel_db::sso::SsoRules;
use zettel_oidc::Client;

use super::asking::Trouble;
use super::logouts::RecentLogouts;
use super::{PROVIDER, SsoConfig};
use crate::AppState;
use crate::app_error::AppError;
use crate::vault::{SecretKeys, Vault};
use zettel_api::ApiErrorCode;

const SECONDS_IN_A_DAY: u64 = 24 * 60 * 60;

/// The provider this server is set up with. There is one per process, because its client holds the
/// provider's keys and limits how often they are read.
#[derive(Debug)]
pub struct SsoProviderState {
    config: SsoConfig,
    client: Client,
    pub(super) logouts: RecentLogouts,
    /// What the tokens for asking about people again are sealed with. `None`: nobody is asked about.
    vault: Option<Vault>,
    /// Why nobody could be asked about, the last time.
    pub(super) trouble: Trouble,
    /// The list of the provider has changed: see `scim/follow.rs`.
    pub(crate) list_changed: Notify,
}

impl SsoProviderState {
    /// Does not ask the provider for anything: it may be down while this server starts.
    ///
    /// It asks about people again only if the settings ask the provider for that (`offline_access`), and only with a
    /// secret key: what it asks with is as good as a password, and is stored.
    pub(crate) fn new(config: SsoConfig, secret_key: Option<&SecretKeys>) -> Self {
        let client = Client::new(config.settings.clone());
        let secret_key = secret_key.filter(|_| config.settings.asks_to_ask_again());
        Self {
            config,
            client,
            logouts: RecentLogouts::default(),
            vault: secret_key.map(Vault::new),
            trouble: Trouble::default(),
            list_changed: Notify::new(),
        }
    }

    #[must_use]
    pub fn config(&self) -> &SsoConfig {
        &self.config
    }

    #[must_use]
    pub fn client(&self) -> &Client {
        &self.client
    }

    /// What opens the tokens, if the provider is asked about people again.
    pub(super) fn vault(&self) -> Option<&Vault> {
        self.vault.as_ref()
    }

    pub(super) fn rules(&self) -> SsoRules {
        let days = u64::from(self.config.session_days);
        SsoRules {
            admin_group: self.config.admin_group.clone(),
            session_lasts: Duration::from_secs(days * SECONDS_IN_A_DAY),
        }
    }
}

/// The provider that an address names. `not_found` if this server has none of that name.
pub(super) fn provider<'a>(
    state: &'a AppState,
    key: &ProviderKey,
) -> Result<&'a SsoProviderState, AppError> {
    let provider = state.sso().filter(|_| key.as_str() == PROVIDER);
    provider.map(AsRef::as_ref).ok_or_else(|| {
        AppError::refused(ApiErrorCode::NotFound, "there is no such sign-in provider")
    })
}
