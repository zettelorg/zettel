//! What a sign-in asks of the provider: any login it remembers, or a new one.

use std::fmt;
use std::num::NonZeroU8;
use std::time::{Duration, SystemTime};

/// How old a login at the provider may be: 1 to 255 seconds.
///
/// Zero is not possible, on purpose: authentik honours `max_age=0` once per session and then lets
/// everything through. A very small value sends somebody on a slow connection around in circles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaxAge(NonZeroU8);

impl MaxAge {
    /// Asked every time in tests with authentik, and long enough for a slow connection.
    pub const THIRTY_SECONDS: Self = Self(NonZeroU8::MIN.saturating_add(29));

    /// `None` for zero.
    #[must_use]
    pub const fn from_secs(seconds: u8) -> Option<Self> {
        match NonZeroU8::new(seconds) {
            Some(seconds) => Some(Self(seconds)),
            None => None,
        }
    }

    #[must_use]
    pub fn as_duration(self) -> Duration {
        Duration::from_secs(self.0.get().into())
    }
}

/// How recent the login at the provider must be: [`AnyLogin`] or [`FreshLogin`]. The choice is part
/// of the attempt's `state`, so it is known again when the browser comes back, whatever happened to
/// the address on its way.
pub trait Login: sealed::Sealed {
    /// What a [`crate::SignIn`] knows about when the person logged in at the provider.
    type Time: fmt::Debug + Clone + PartialEq + Eq;
}

/// A session the provider still has is good enough.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnyLogin;

/// The person has to log in again, unless they did so within this time (`max_age`).
///
/// A browser can take that wish out of the address, so asking proves nothing. The proof is the time
/// of the login in the ID token, which must be there for such an attempt (OpenID Connect Core,
/// 3.1.3.7). [`crate::SignIn::is_fresh`] compares it with the time the attempt began.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FreshLogin(pub MaxAge);

impl Login for AnyLogin {
    type Time = ();
}

impl Login for FreshLogin {
    type Time = SystemTime;
}

pub(crate) mod sealed {
    use super::{AnyLogin, FreshLogin, Login, MaxAge, SystemTime};
    use crate::Error;

    pub trait Sealed: Sized {
        /// Tells the `state` of one kind of attempt from the other.
        const STATE: &'static str;

        /// What the authorization address says about it.
        fn max_age(&self) -> Option<MaxAge>;

        /// Asks for the login time of a token only if the provider was asked for it. If it was, a
        /// token without one is an error.
        fn time(
            claim: impl FnOnce() -> Result<SystemTime, Error>,
        ) -> Result<<Self as Login>::Time, Error>
        where
            Self: Login;
    }

    impl Sealed for AnyLogin {
        const STATE: &'static str = "zettel oidc state, any login";

        fn max_age(&self) -> Option<MaxAge> {
            None
        }

        fn time(_: impl FnOnce() -> Result<SystemTime, Error>) -> Result<(), Error> {
            Ok(())
        }
    }

    impl Sealed for FreshLogin {
        const STATE: &'static str = "zettel oidc state, fresh login";

        fn max_age(&self) -> Option<MaxAge> {
            Some(self.0)
        }

        fn time(claim: impl FnOnce() -> Result<SystemTime, Error>) -> Result<SystemTime, Error> {
            claim()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_max_age_is_never_zero() {
        assert_eq!(MaxAge::from_secs(0), None);
        let thirty = MaxAge::from_secs(30).unwrap();
        assert_eq!(thirty, MaxAge::THIRTY_SECONDS);
        assert_eq!(thirty.as_duration(), Duration::from_secs(30));
    }
}
