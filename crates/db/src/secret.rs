//! How secrets are stored.

use std::fmt;
use std::marker::PhantomData;

use sha2::{Digest as _, Sha256};
use subtle::ConstantTimeEq as _;
use zettel_api::{
    ApiTokenSecret, AppSignInCode, AppSignInVerifier, InviteToken, PublicLinkSecret, ResetToken,
    ScimSecret, SetupToken, is_hex_secret,
};

/// A secret that is stored as its hash.
pub trait Secret {
    /// The secret as it travels.
    fn text(&self) -> &str;
}

macro_rules! secrets {
    ($($name:ident),+) => {
        $(impl Secret for $name {
            fn text(&self) -> &str {
                self.expose()
            }
        })+
    };
}

secrets!(
    ApiTokenSecret,
    AppSignInCode,
    AppSignInVerifier,
    InviteToken,
    PublicLinkSecret,
    ResetToken,
    ScimSecret,
    SetupToken,
    SessionSecret
);

/// What a browser holds to stay signed in. It travels only in a cookie, never in JSON, so it is not
/// a wire type.
#[derive(Clone)]
pub struct SessionSecret(String);

impl SessionSecret {
    /// Writes `random` the way it travels.
    #[must_use]
    pub fn from_bytes(random: &[u8; 32]) -> Self {
        Self(hex::encode(random))
    }

    /// Reads what a browser sent. `None` if it cannot be a secret, so junk costs no query.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        is_hex_secret(text).then(|| Self(text.to_owned()))
    }

    /// The secret itself, for the cookie.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SessionSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SessionSecret(..)")
    }
}

/// The SHA-256 of a secret: the only form in which one is stored or looked up. A plain hash is
/// enough, because every secret has 32 random bytes and so cannot be guessed; passwords are
/// hashed differently.
///
/// Looking one up through its unique index needs no constant-time comparison: whoever measures it
/// learns about a hash, and cannot find a secret for one.
///
/// It remembers what it is the hash of, so one kind cannot be looked up as another:
///
/// ```
/// use zettel_api::{InviteToken, ResetToken};
/// use zettel_db::SecretHash;
///
/// fn reset_password(_: &SecretHash<ResetToken>) {}
/// reset_password(&SecretHash::of(&ResetToken::from_bytes(&[0; 32])));
/// ```
///
/// ```compile_fail
/// use zettel_api::{InviteToken, ResetToken};
/// use zettel_db::SecretHash;
///
/// fn reset_password(_: &SecretHash<ResetToken>) {}
/// reset_password(&SecretHash::of(&InviteToken::from_bytes(&[0; 32])));
/// ```
///
/// Nor can it be made from any text:
///
/// ```compile_fail
/// let hash = zettel_db::SecretHash::of("text");
/// ```
pub struct SecretHash<S> {
    hash: [u8; 32],
    of: PhantomData<fn() -> S>,
}

impl<S: Secret> SecretHash<S> {
    /// Hashes a secret as it is written on the wire (its text, not the bytes behind it).
    #[must_use]
    pub fn of(secret: &S) -> Self {
        Self {
            hash: Sha256::digest(secret.text()).into(),
            of: PhantomData,
        }
    }
}

impl<S> SecretHash<S> {
    /// One that was stored before, read back from its column. `None` if it is not 32 bytes.
    pub(crate) fn stored(hash: &[u8]) -> Option<Self> {
        Some(Self {
            hash: hash.try_into().ok()?,
            of: PhantomData,
        })
    }

    /// Whether `stored` is this hash, for the places that compare instead of looking up. Takes the
    /// same time wherever the two differ.
    #[must_use]
    pub fn matches(&self, stored: &[u8]) -> bool {
        self.hash.as_slice().ct_eq(stored).into()
    }

    /// What is stored.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.hash
    }
}

// Written out, because a derive would ask the same of `S`.
impl<S> Clone for SecretHash<S> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<S> Copy for SecretHash<S> {}

impl<S> fmt::Debug for SecretHash<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretHash(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hash_is_the_sha_256_of_the_text() {
        let secret = SessionSecret::from_bytes(&[0xab; 32]);
        assert_eq!(secret.expose(), "ab".repeat(32));
        let hash = SecretHash::of(&secret);
        assert_eq!(hash.as_bytes(), Sha256::digest("ab".repeat(32)).as_slice());
        assert!(hash.matches(hash.as_bytes()));
        let other = SecretHash::of(&SessionSecret::from_bytes(&[0xac; 32]));
        assert!(!hash.matches(other.as_bytes()));
        assert!(!hash.matches(&hash.as_bytes()[..31]));
        assert!(!hash.matches(&[]));
        assert_eq!(
            format!("{hash:?} {secret:?}"),
            "SecretHash(..) SessionSecret(..)"
        );
    }

    #[test]
    fn only_what_the_server_writes_is_a_session_secret() {
        let good = "ab".repeat(32);
        assert!(SessionSecret::parse(&good).is_some());
        for junk in ["", "x", &good.to_uppercase(), &good[1..]] {
            assert!(SessionSecret::parse(junk).is_none(), "{junk}");
        }
    }
}
