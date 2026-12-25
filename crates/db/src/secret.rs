//! How secrets are stored.

use std::fmt;

use sha2::{Digest as _, Sha256};
use subtle::ConstantTimeEq as _;

/// The SHA-256 of a secret: the only form in which one is stored or looked up. A plain hash is
/// enough, because every secret has 32 random bytes and so cannot be guessed; passwords are
/// hashed differently.
///
/// Looking one up through its unique index needs no constant-time comparison: whoever measures it
/// learns about a hash, and cannot find a secret for one.
#[derive(Clone, Copy)]
pub struct SecretHash([u8; 32]);

impl SecretHash {
    /// Hashes a secret as it is written on the wire (its text, not the bytes behind it).
    #[must_use]
    pub fn of(secret: &str) -> Self {
        Self(Sha256::digest(secret).into())
    }

    /// Whether `stored` is this hash, for the places that compare instead of looking up. Takes the
    /// same time wherever the two differ.
    #[must_use]
    pub fn matches(&self, stored: &[u8]) -> bool {
        self.0.as_slice().ct_eq(stored).into()
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for SecretHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretHash(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hash_is_the_sha_256_of_the_text() {
        let hash = SecretHash::of("abc");
        assert_eq!(
            hash.as_bytes()[..4],
            [0xba, 0x78, 0x16, 0xbf],
            "the first bytes of the published test vector"
        );
        assert!(hash.matches(hash.as_bytes()));
        assert!(!hash.matches(SecretHash::of("abd").as_bytes()));
        assert!(!hash.matches(&hash.as_bytes()[..31]));
        assert!(!hash.matches(&[]));
        assert_eq!(format!("{hash:?}"), "SecretHash(..)");
    }
}
