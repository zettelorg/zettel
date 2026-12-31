//! What the provider is asked with about people again, at rest: sealed, and bound to whom it is about, so that it opens
//! for nobody else.
//!
//! Whoever has one and the secret of this server at the provider could read what the provider says about the person.
//! One that does not open any more, because the secret key is another one, costs nothing but the next sign-in.

use zettel_db::sso::{Asking, SealedRefreshToken, StoredToken};
use zettel_oidc::RefreshToken;

use crate::vault::{Resealed, Sealing, Tried, Vault};

pub(super) fn seal(
    vault: &Vault,
    token: &RefreshToken,
    subject: &str,
) -> anyhow::Result<SealedRefreshToken> {
    let text = token.expose().as_bytes();
    let sealed = vault.seal(Sealing::RefreshTokens, text, subject.as_bytes())?;
    Ok(SealedRefreshToken::new(sealed))
}

/// **The only way from what is stored to a token.** `None` if it was sealed with another secret key, or for somebody
/// else.
pub(super) fn open(vault: &Vault, asking: &Asking) -> Option<RefreshToken> {
    let (sealed, subject) = (asking.token().as_bytes(), asking.subject().as_bytes());
    let opened = vault.open(Sealing::RefreshTokens, sealed, subject)?;
    Some(RefreshToken::new(String::from_utf8(opened).ok()?))
}

/// With which key it opens.
pub(crate) fn tried(vault: &Vault, stored: &StoredToken) -> Tried {
    let (sealed, subject) = (stored.token().as_bytes(), stored.subject().as_bytes());
    vault.try_open(Sealing::RefreshTokens, sealed, subject)
}

/// The same token sealed with the present key, if it is sealed with one from before.
pub(crate) fn seal_again(
    vault: &Vault,
    stored: &StoredToken,
) -> anyhow::Result<Option<SealedRefreshToken>> {
    let (sealed, subject) = (stored.token().as_bytes(), stored.subject().as_bytes());
    let again = vault.seal_again(Sealing::RefreshTokens, sealed, subject)?;
    Ok(again.map(Resealed::into_bytes).map(SealedRefreshToken::new))
}
