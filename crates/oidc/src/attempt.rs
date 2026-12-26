use std::fmt;
use std::marker::PhantomData;

use base64::Engine as _;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use ring::rand::SecureRandom as _;
use ring::{digest, hmac, rand};

use crate::login::{AnyLogin, FreshLogin, Login};

const NONCE: &str = "zettel oidc nonce";
const VERIFIER: &str = "zettel oidc pkce";

/// The one secret of a sign-in attempt.
///
/// It lives in a cookie of the browser that started the attempt, and `state`, `nonce` and the PKCE
/// verifier are derived from it. So a callback only fits the browser it belongs to, and the server
/// stores nothing that would help whoever reads its database.
pub struct AttemptSecret([u8; 32]);

/// A callback whose `state` belongs to the attempt of this browser. The only thing
/// [`crate::Client::redeem`] accepts, so nobody can leave that check out.
pub struct Returned<'a, L> {
    attempt: &'a AttemptSecret,
    login: PhantomData<L>,
}

/// A returned attempt, by what it asked the provider for.
#[derive(Debug)]
pub enum Answer<'a> {
    AnyLogin(Returned<'a, AnyLogin>),
    FreshLogin(Returned<'a, FreshLogin>),
}

impl AttemptSecret {
    /// A new one from the operating system. `None` if that has no randomness to give.
    #[must_use]
    pub fn random() -> Option<Self> {
        let mut bytes = [0; 32];
        rand::SystemRandom::new().fill(&mut bytes).ok()?;
        Some(Self(bytes))
    }

    /// Reads what [`Self::to_cookie`] wrote.
    #[must_use]
    pub fn from_cookie(text: &str) -> Option<Self> {
        let bytes = BASE64_URL_SAFE_NO_PAD.decode(text).ok()?;
        Some(Self(bytes.try_into().ok()?))
    }

    /// The secret itself: 43 letters, digits, `-` and `_`. For the cookie and nothing else.
    #[must_use]
    pub fn to_cookie(&self) -> String {
        BASE64_URL_SAFE_NO_PAD.encode(self.0)
    }

    fn key(&self) -> hmac::Key {
        hmac::Key::new(hmac::HMAC_SHA256, &self.0)
    }

    fn derive(&self, label: &str) -> String {
        BASE64_URL_SAFE_NO_PAD.encode(hmac::sign(&self.key(), label.as_bytes()))
    }

    /// Whether `text` is what [`Self::derive`] makes of `label`, compared in constant time.
    fn derives(&self, label: &str, text: &str) -> bool {
        BASE64_URL_SAFE_NO_PAD
            .decode(text)
            .is_ok_and(|tag| hmac::verify(&self.key(), label.as_bytes(), &tag).is_ok())
    }

    /// Travels to the provider and back. The server keeps its hash, to let each attempt work once.
    #[must_use]
    pub fn state<L: Login>(&self) -> String {
        self.derive(L::STATE)
    }

    /// Checks the `state` of a callback. `None`: it belongs to another browser or attempt.
    #[must_use]
    pub fn answer(&self, state: &str) -> Option<Answer<'_>> {
        if let Some(returned) = self.returned(state) {
            return Some(Answer::AnyLogin(returned));
        }
        self.returned(state).map(Answer::FreshLogin)
    }

    fn returned<L: Login>(&self, state: &str) -> Option<Returned<'_, L>> {
        self.derives(L::STATE, state).then_some(Returned {
            attempt: self,
            login: PhantomData,
        })
    }

    /// Comes back inside the ID token.
    pub(crate) fn nonce(&self) -> String {
        self.derive(NONCE)
    }

    /// The `S256` hash of the PKCE verifier, sent up front.
    pub(crate) fn challenge(&self) -> String {
        let hash = digest::digest(&digest::SHA256, self.derive(VERIFIER).as_bytes());
        BASE64_URL_SAFE_NO_PAD.encode(hash)
    }
}

impl<L: Login> Returned<'_, L> {
    pub(crate) fn has_nonce(&self, nonce: &str) -> bool {
        self.attempt.derives(NONCE, nonce)
    }

    /// Proves to the token endpoint that whoever redeems the code also asked for it.
    pub(crate) fn verifier(&self) -> String {
        self.attempt.derive(VERIFIER)
    }
}

impl fmt::Debug for AttemptSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AttemptSecret(..)")
    }
}

impl<L> fmt::Debug for Returned<'_, L> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Returned(..)")
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::login::sealed::Sealed as _;

    #[test]
    fn everything_follows_from_the_secret_in_the_cookie() {
        let a = AttemptSecret::random().unwrap();
        let b = AttemptSecret::from_cookie(&a.to_cookie()).unwrap();
        assert_eq!(a.state::<AnyLogin>(), b.state::<AnyLogin>());
        assert_eq!(a.nonce(), b.nonce());
        assert_eq!(a.challenge(), b.challenge());
        let other = AttemptSecret::random().unwrap();
        assert_ne!(a.state::<AnyLogin>(), other.state::<AnyLogin>());
    }

    #[test]
    fn two_labels_never_give_the_same_value() {
        let a = AttemptSecret::random().unwrap();
        let labels = [AnyLogin::STATE, FreshLogin::STATE, NONCE, VERIFIER];
        let mut values: HashSet<_> = labels.iter().map(|label| a.derive(label)).collect();
        values.insert(a.to_cookie());
        values.insert(a.challenge());
        assert_eq!(values.len(), labels.len() + 2);
    }

    #[test]
    fn the_challenge_is_the_hash_of_the_verifier() {
        // The example of RFC 7636, appendix B, checks the encoding.
        let hash = digest::digest(
            &digest::SHA256,
            b"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk",
        );
        assert_eq!(
            BASE64_URL_SAFE_NO_PAD.encode(hash),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        let a = AttemptSecret::random().unwrap();
        let verifier = a.derive(VERIFIER);
        assert_eq!(verifier.len(), 43, "RFC 7636 asks for 43 to 128 characters");
        let hash = digest::digest(&digest::SHA256, verifier.as_bytes());
        assert_eq!(a.challenge(), BASE64_URL_SAFE_NO_PAD.encode(hash));
    }

    #[test]
    fn only_the_state_of_this_attempt_is_an_answer() {
        let a = AttemptSecret::random().unwrap();
        assert!(matches!(
            a.answer(&a.state::<AnyLogin>()),
            Some(Answer::AnyLogin(_))
        ));
        assert!(matches!(
            a.answer(&a.state::<FreshLogin>()),
            Some(Answer::FreshLogin(_))
        ));
        let state = a.state::<AnyLogin>();
        let other = AttemptSecret::random().unwrap();
        for wrong in [
            String::new(),
            other.state::<AnyLogin>(),
            a.nonce(),
            a.derive(VERIFIER),
            a.to_cookie(),
            state[..42].to_owned(),
            format!("{state}="),
            state.to_lowercase(),
        ] {
            assert!(a.answer(&wrong).is_none(), "{wrong}");
        }
    }

    #[test]
    fn only_a_whole_secret_is_read_from_a_cookie() {
        let good = AttemptSecret::random().unwrap().to_cookie();
        for wrong in ["", "AA", &good[..42], &format!("{good}AA"), "%"] {
            assert!(AttemptSecret::from_cookie(wrong).is_none(), "{wrong}");
        }
    }

    #[test]
    fn debug_shows_no_secret() {
        let a = AttemptSecret::random().unwrap();
        assert_eq!(format!("{a:?}"), "AttemptSecret(..)");
        let answer = a.answer(&a.state::<AnyLogin>());
        assert_eq!(format!("{answer:?}"), "Some(AnyLogin(Returned(..)))");
    }
}
