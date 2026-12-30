//! What an ID token must say about the sign-in it belongs to.

use std::time::SystemTime;

use crate::Error;
use crate::attempt::Returned;
use crate::login::Login;
use crate::object::Object;
use crate::person::{Person, Profile, ProviderSession, Subject};
use crate::token::{Kind, Now, moment};

/// How old an ID token fresh from the provider may be, in seconds.
const MAX_AGE: i64 = 600;

/// The ID token of one attempt.
pub(crate) struct IdToken<'r, 'a, L>(pub(crate) &'r Returned<'a, L>);

impl<L: Login> Kind for IdToken<'_, '_, L> {
    const NAME: &'static str = "an ID token";
    const TYPES: &'static [&'static str] = &["JWT"];
    type Content = (Person, L::Time);

    fn content(&self, claims: &Object, now: Now) -> Result<Self::Content, Error> {
        check_age(claims, now)?;
        check_nonce(claims, self.0)?;
        let person = Person {
            subject: Subject::required(claims)?,
            session: ProviderSession::optional(claims)?,
            logged_in_at: said_login(claims),
            profile: Profile::read(claims),
        };
        Ok((person, L::time(|| login_time(claims, now))?))
    }
}

/// When the person last logged in at the provider (`auth_time`).
fn login_time(claims: &Object, now: Now) -> Result<SystemTime, Error> {
    let at = claims.time("auth_time")?;
    now.check_not_ahead(at, "login time")?;
    moment(at).ok_or_else(|| claims.unusable("auth_time"))
}

/// The same, if the token says it, and nobody relies on it as proof.
pub(crate) fn said_login(claims: &Object) -> Option<SystemTime> {
    moment(claims.optional_time("auth_time").ok()??)
}

pub(crate) fn check_age(claims: &Object, now: Now) -> Result<(), Error> {
    if claims.time("iat")? >= now.0 - MAX_AGE {
        return Ok(());
    }
    Err(Error::invalid(
        "an ID token is too old. Compare the clocks of both servers",
    ))
}

fn check_nonce<L: Login>(claims: &Object, attempt: &Returned<'_, L>) -> Result<(), Error> {
    if attempt.has_nonce(claims.text("nonce")?) {
        return Ok(());
    }
    Err(Error::invalid("an ID token belongs to another sign-in"))
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use serde_json::{Value, json};

    use super::*;
    use crate::attempt::{Answer, AttemptSecret};
    use crate::login::{AnyLogin, FreshLogin};

    const NOW: i64 = 1_800_000_000;

    fn claims(value: &Value) -> Object {
        Object::from_value("an ID token", value).unwrap()
    }

    #[test]
    fn a_token_is_at_most_ten_minutes_old() {
        let age = |seconds: i64| check_age(&claims(&json!({"iat": NOW - seconds})), Now(NOW));
        assert!(age(600).is_ok());
        assert!(age(601).is_err());
        assert!(check_age(&claims(&json!({})), Now(NOW)).is_err());
    }

    #[test]
    fn the_nonce_is_the_one_of_this_attempt() {
        let (a, b) = (
            AttemptSecret::random().unwrap(),
            AttemptSecret::random().unwrap(),
        );
        let Some(Answer::AnyLogin(returned)) = a.answer(&a.state::<AnyLogin>()) else {
            panic!("the state is right");
        };
        assert!(check_nonce(&claims(&json!({"nonce": a.nonce()})), &returned).is_ok());
        for wrong in [
            json!(b.nonce()),
            json!(a.state::<AnyLogin>()),
            json!(a.nonce()[1..]),
            json!(""),
            json!(1),
            Value::Null,
        ] {
            let outcome = check_nonce(&claims(&json!({ "nonce": wrong })), &returned);
            assert!(outcome.is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_login_time_that_was_asked_for_must_be_there() {
        use crate::login::sealed::Sealed as _;

        let at = |value: Value| {
            FreshLogin::time(|| login_time(&claims(&json!({ "auth_time": value })), Now(NOW)))
        };
        let expected = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        assert_eq!(at(json!(NOW)), Ok(expected));
        for wrong in [Value::Null, json!("1"), json!(-1), json!(NOW + 61)] {
            assert!(at(wrong.clone()).is_err(), "{wrong}");
        }
        assert_eq!(
            AnyLogin::time(|| login_time(&claims(&json!({})), Now(NOW))),
            Ok(())
        );
    }
}
