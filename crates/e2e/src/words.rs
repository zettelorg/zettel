//! Making the values that go over the wire, which check what they are made from.

use anyhow::{Context as _, Result};
use zettel_api::{CopyableLink, NewPassword};

/// A name, an address or a secret from its text.
///
/// # Errors
///
/// Fails if the server would refuse it as well.
pub fn typed<T>(text: &str) -> Result<T>
where
    T: TryFrom<String, Error: std::error::Error + Send + Sync + 'static>,
{
    Ok(T::try_from(text.to_owned())?)
}

/// The secret at the end of a link, for which nobody has to open a browser.
///
/// # Errors
///
/// Fails if there is none.
pub fn secret_in<T>(link: &CopyableLink) -> Result<T>
where
    T: TryFrom<String, Error: std::error::Error + Send + Sync + 'static>,
{
    let (_, secret) = link.url.expose().split_once('#').context("no secret")?;
    typed(secret)
}

/// The password of everybody who gets an account in a test.
///
/// # Errors
///
/// Fails if it is too weak for this server.
pub fn password() -> Result<NewPassword> {
    typed(zettel_test_support::fixtures::PASSWORD)
}
