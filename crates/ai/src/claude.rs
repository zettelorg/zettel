//! The client for the Claude API: the official SDK, over a connection of ours.
//!
//! The SDK is young and changes often. What we count on is in the tests, so a release that breaks it does not
//! get in: nothing is sent but through our connection, never twice and never to another address, an answer has an
//! end, and a message goes back as it came.

use std::fmt;
use std::time::Duration;

use anthropic::transport::HttpClient;
use anthropic::{Client, ClientBuilder, ConfigError};
use url::Url;

/// The largest event of a stream, in bytes. The SDK allows 64 MiB, and several answers come at the same time.
const EVENT: usize = 1 << 20;
/// The largest answer that is read as a whole, such as the list of models.
const ANSWER: usize = 4 << 20;
/// For one answer from beginning to end, also if it never stops coming.
const WHOLE_ANSWER: Duration = Duration::from_secs(5 * 60);

/// What proves to a provider who pays.
#[derive(Clone)]
pub struct ProviderKey(String);

impl ProviderKey {
    #[must_use]
    pub fn new(key: String) -> Self {
        Self(key)
    }
}

impl fmt::Debug for ProviderKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

/// A client that sends everything through `connection`, which decides what may be reached. It takes nothing
/// from the environment: a key that lies there by chance would be used for somebody else.
///
/// # Errors
///
/// If the key or the address cannot be sent.
pub fn client(
    base: &Url,
    key: &ProviderKey,
    connection: impl HttpClient,
) -> Result<Client, ConfigError> {
    ClientBuilder::new()
        .api_key(key.0.as_str())
        .base_url(base.as_str())
        .http_client(connection)
        // Whoever asks knows what a second time costs, and whether something was heard already.
        .max_retries(0)
        // The question would go along to wherever the first address says.
        .max_redirects(0)
        .max_event_bytes(EVENT)
        .max_response_bytes(ANSWER)
        .total_timeout(WHOLE_ANSWER)
        .build()
}

#[cfg(test)]
#[path = "claude_tests.rs"]
mod tests;
