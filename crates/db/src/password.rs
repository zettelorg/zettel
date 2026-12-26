//! Passwords, as they are stored and as proof that somebody knew one.

use std::fmt;

use password_auth::VerifyError;
use sha2::{Digest as _, Sha256};
use zettel_api::{NewPassword, PasswordInput};

/// A hashed password in PHC form (`$argon2id$…`), the only form in which one is stored.
///
/// Hashing and checking take a while and 19 MiB on purpose. The server does both in a queue.
#[derive(Clone, PartialEq, Eq)]
pub struct PasswordHash(String);

/// Proof that somebody typed the right password for an account: [`PasswordHash::verify`] makes the
/// only ones. A hash that was merely read from the database is not enough to sign in with:
///
/// ```compile_fail
/// # async fn example(db: &zettel_db::Db, session: zettel_db::NewSession<'_>, user: zettel_api::UserId, stored: zettel_db::PasswordHash) {
/// db.start_session(user, &stored, session, zettel_api::PasswordSignIn::Everyone, None).await;
/// # }
/// ```
///
/// ```
/// # async fn example(db: &zettel_db::Db, session: zettel_db::NewSession<'_>, user: zettel_api::UserId, stored: zettel_db::PasswordHash, typed: zettel_api::PasswordInput) {
/// if let Some(verified) = stored.verify(&typed) {
///     let policy = zettel_api::PasswordSignIn::Everyone;
///     let _ = db.start_session(user, &verified, session, policy, None).await;
/// }
/// # }
/// ```
#[derive(Clone, PartialEq, Eq)]
pub struct VerifiedPassword(PasswordHash);

/// Text that is not a password hash. It is not repeated here: it could be a password.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("this is not a password hash")]
pub struct NotAHash;

/// Belongs to no account. It was made from 32 random bytes that nobody kept.
const NOBODY: &str = "$argon2id$v=19$m=19456,t=2,p=1$CqAUGoKYSuwG5rdRNN2SVw$\
                      W/rP5yJoPSpckMJttwa5ZoB+G0h36tAksHNtbk8iEMY";

impl PasswordHash {
    /// Hashes a new password.
    #[must_use]
    pub fn of(password: &NewPassword) -> Self {
        Self(password_auth::generate_hash(password.expose()))
    }

    /// A hash to check for an account that does not exist, so that the answer takes as long as for
    /// one that does.
    #[must_use]
    pub fn nobody() -> Self {
        Self(NOBODY.to_owned())
    }

    /// Checks what somebody typed.
    #[must_use]
    pub fn verify(&self, password: &PasswordInput) -> Option<VerifiedPassword> {
        match password_auth::verify_password(password.expose(), &self.0) {
            Ok(()) => Some(VerifiedPassword(self.clone())),
            Err(VerifyError::PasswordInvalid | VerifyError::Parse(_)) => None,
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }

    /// The SHA-256 of the hash. It says which password was checked, for something that is stored
    /// between the check and what the check is for. A new password changes it, and so does choosing
    /// the same one again, because of the salt.
    pub(crate) fn fingerprint(&self) -> [u8; 32] {
        Sha256::digest(&self.0).into()
    }
}

impl VerifiedPassword {
    /// The hash the password was checked against, to compare with the one stored by now.
    pub(crate) fn hash(&self) -> &PasswordHash {
        &self.0
    }
}

/// Reads a stored hash. Plaintext is refused, so it cannot be stored by mistake either.
impl TryFrom<String> for PasswordHash {
    type Error = NotAHash;

    fn try_from(stored: String) -> Result<Self, NotAHash> {
        let is_hash =
            stored.starts_with("$argon2id$") && password_auth::is_hash_obsolete(&stored).is_ok();
        is_hash.then_some(Self(stored)).ok_or(NotAHash)
    }
}

impl fmt::Debug for PasswordHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PasswordHash(..)")
    }
}

impl fmt::Debug for VerifiedPassword {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("VerifiedPassword(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(password: &str) -> PasswordInput {
        PasswordInput::try_from(password.to_owned()).unwrap()
    }

    #[test]
    fn only_the_right_password_is_verified() {
        let password = NewPassword::try_from("correct horse".to_owned()).unwrap();
        let hash = PasswordHash::of(&password);
        let verified = hash.verify(&typed("correct horse"));
        assert_eq!(verified.as_ref().map(VerifiedPassword::hash), Some(&hash));
        assert_eq!(hash.verify(&typed("wrong horse")), None);
        assert_eq!(
            format!("{hash:?} {verified:?}"),
            "PasswordHash(..) Some(VerifiedPassword(..))"
        );
        assert_eq!(PasswordHash::try_from(hash.as_str().to_owned()), Ok(hash));
    }

    #[test]
    fn a_fingerprint_changes_with_the_password_and_with_the_salt() {
        let password = NewPassword::try_from("correct horse".to_owned()).unwrap();
        let (one, two) = (PasswordHash::of(&password), PasswordHash::of(&password));
        assert_eq!(one.fingerprint(), one.clone().fingerprint());
        assert_ne!(one.fingerprint(), two.fingerprint());
        // As Postgres makes it: `sha256(convert_to(password_hash, 'UTF8'))`.
        assert_eq!(
            hex::encode(PasswordHash::nobody().fingerprint()),
            hex::encode(Sha256::digest(NOBODY.as_bytes()))
        );
    }

    #[test]
    fn plaintext_is_no_hash() {
        for text in [
            "",
            "correct horse",
            "$argon2id$",
            "$argon2id$correct horse",
            "$x$y",
        ] {
            assert_eq!(
                PasswordHash::try_from(text.to_owned()),
                Err(NotAHash),
                "{text}"
            );
        }
    }

    /// If the defaults change, an unknown account would again answer faster or slower than a real
    /// one: make a new constant then.
    #[test]
    fn checking_nobody_costs_as_much_as_checking_somebody() {
        assert_eq!(password_auth::is_hash_obsolete(NOBODY).ok(), Some(false));
        assert_eq!(
            PasswordHash::try_from(NOBODY.to_owned()),
            Ok(PasswordHash::nobody())
        );
        assert_eq!(PasswordHash::nobody().verify(&typed("")), None);
    }
}
