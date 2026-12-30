//! What the provider is asked with about people again, at rest: sealed, and bound to whom it is about, so that it opens
//! for nobody else.
//!
//! Whoever has one and the secret of this server at the provider could read what the provider says about the person.
//! One that does not open any more, because the secret key is another one, costs nothing but the next sign-in.

use zettel_db::sso::{Asking, SealedRefreshToken};
use zettel_oidc::RefreshToken;

use crate::vault::{Sealing, Vault};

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
