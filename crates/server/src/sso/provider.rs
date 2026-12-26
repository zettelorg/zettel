//! The provider, as the handlers use it.

use zettel_oidc::Client;

use super::SsoConfig;

/// The provider this server is set up with. There is one per process, because its client holds the
/// provider's keys and limits how often they are read.
#[derive(Debug)]
pub struct SsoProviderState {
    config: SsoConfig,
    client: Client,
}

impl SsoProviderState {
    /// Does not ask the provider for anything: it may be down while this server starts.
    pub(crate) fn new(config: SsoConfig) -> Self {
        let client = Client::new(config.settings.clone());
        Self { config, client }
    }

    #[must_use]
    pub fn config(&self) -> &SsoConfig {
        &self.config
    }

    #[must_use]
    pub fn client(&self) -> &Client {
        &self.client
    }
}
