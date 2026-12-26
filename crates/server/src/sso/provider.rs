//! The provider, as the handlers use it.

use std::time::Duration;

use zettel_api::ProviderKey;
use zettel_db::sso::SsoRules;
use zettel_oidc::Client;

use super::logouts::RecentLogouts;
use super::{PROVIDER, SsoConfig};
use crate::AppState;
use crate::app_error::AppError;
use zettel_api::ApiErrorCode;

const SECONDS_IN_A_DAY: u64 = 24 * 60 * 60;

/// The provider this server is set up with. There is one per process, because its client holds the
/// provider's keys and limits how often they are read.
#[derive(Debug)]
pub struct SsoProviderState {
    config: SsoConfig,
    client: Client,
    pub(super) logouts: RecentLogouts,
}

impl SsoProviderState {
    /// Does not ask the provider for anything: it may be down while this server starts.
    pub(crate) fn new(config: SsoConfig) -> Self {
        let client = Client::new(config.settings.clone());
        Self {
            config,
            client,
            logouts: RecentLogouts::default(),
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
