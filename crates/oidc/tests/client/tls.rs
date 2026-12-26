use std::sync::Arc;

use anyhow::{Result, ensure};
use rustls::crypto::CryptoProvider;

/// nextest gives each test a process of its own, so nothing else has chosen a provider here.
#[test]
fn a_plain_client_needs_a_crypto_provider() -> Result<()> {
    if CryptoProvider::get_default().is_none() {
        ensure!(std::panic::catch_unwind(reqwest::Client::new).is_err());
    }
    zettel_oidc::use_ring();
    zettel_oidc::use_ring();
    let provider: &Arc<CryptoProvider> =
        CryptoProvider::get_default().ok_or_else(|| anyhow::anyhow!("no provider"))?;
    ensure!(!provider.cipher_suites.is_empty() && !provider.kx_groups.is_empty());
    reqwest::Client::builder().build()?;
    Ok(())
}
