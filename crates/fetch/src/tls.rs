//! TLS as every client here has it: with the certificates of the system.

use std::sync::Arc;

use rustls::ClientConfig;
use rustls::client::Resumption;
use rustls::crypto::CryptoProvider;
use rustls_platform_verifier::BuilderVerifierExt as _;
use tokio::sync::OnceCell;
use tokio_rustls::TlsConnector;

use crate::Failure;

/// Made when it is needed the first time. Clones share it.
#[derive(Debug, Clone, Default)]
pub(crate) struct Tls(Arc<OnceCell<Arc<ClientConfig>>>);

impl Tls {
    pub(crate) fn with(config: ClientConfig) -> Self {
        Self(Arc::new(OnceCell::from(Arc::new(settled(config)))))
    }

    /// Fails while the system has no certificates, and reads them again the next time.
    pub(crate) async fn connector(&self) -> Result<TlsConnector, Failure> {
        let config = self.0.get_or_try_init(|| async {
            // Reads files.
            let made = tokio::task::spawn_blocking(config).await;
            let made = made
                .map_err(in_words)
                .and_then(|made| made.map_err(in_words));
            made.map(Arc::new)
        });
        let config = config.await.map_err(|error| {
            tracing::error!(error, "there are no certificates to check other sites with");
            Failure::NotReached
        })?;
        Ok(TlsConnector::from(Arc::clone(config)))
    }
}

fn in_words(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn config() -> Result<ClientConfig, rustls::Error> {
    zettel_tls::use_ring();
    let none = || rustls::Error::General("this process has no TLS".to_owned());
    let provider = CryptoProvider::get_default().ok_or_else(none)?;
    let config = ClientConfig::builder_with_provider(Arc::clone(provider));
    let config = config
        .with_safe_default_protocol_versions()?
        .with_platform_verifier()?;
    Ok(settled(config.with_no_client_auth()))
}

/// What does not depend on whom to trust.
fn settled(mut config: ClientConfig) -> ClientConfig {
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    // A site could know this server again by it.
    config.resumption = Resumption::disabled();
    config
}
