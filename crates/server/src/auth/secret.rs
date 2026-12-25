//! New secrets.

use std::fmt;

use zettel_db::SecretHash;

/// 32 bytes from the operating system, for every secret the server makes.
///
/// # Errors
///
/// Fails if the operating system has no randomness to give.
pub fn random_bytes() -> Result<[u8; 32], getrandom::Error> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes)?;
    Ok(bytes)
}

/// What a browser holds to stay signed in. It travels only in a cookie, never in JSON.
pub struct SessionSecret(String);

impl SessionSecret {
    /// Makes the secret of a new session.
    ///
    /// # Errors
    ///
    /// See [`random_bytes`].
    pub fn random() -> Result<Self, getrandom::Error> {
        random_bytes().map(|bytes| Self(hex::encode(bytes)))
    }

    /// What to store and look up.
    #[must_use]
    pub fn hash(&self) -> SecretHash {
        SecretHash::of(&self.0)
    }

    /// The secret itself, for the cookie.
    pub(super) fn expose(&self) -> &str {
        &self.0
    }

    /// Whether `value` looks like one, so that junk is ignored without asking the database.
    pub(super) fn is_plausible(value: &str) -> bool {
        value.len() == 64
            && value
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    }
}

impl fmt::Debug for SessionSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SessionSecret(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_plausible_different_and_hidden() {
        let (one, two) = (
            SessionSecret::random().unwrap(),
            SessionSecret::random().unwrap(),
        );
        assert!(SessionSecret::is_plausible(one.expose()));
        assert_ne!(one.expose(), two.expose());
        assert_eq!(format!("{one:?}"), "SessionSecret(..)");
    }
}
