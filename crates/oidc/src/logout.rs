//! Back-channel logout: the provider says that somebody's session is over.

use std::time::SystemTime;

use serde_json::Value;

use crate::Error;
use crate::object::Object;
use crate::person::{ProviderSession, Subject};
use crate::token::{Kind, Now, moment};

const EVENT: &str = "http://schemas.openid.net/event/backchannel-logout";

/// What a verified logout token says.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Logout {
    pub ended: Ended,
    /// When the provider wrote it. A token may arrive late or twice, so sessions that began after
    /// it are not meant.
    pub issued_at: SystemTime,
}

/// Which sessions are over. A token names at least one of the two.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    /// One session of this person. Look for both: a session may have been stored without its name.
    SessionOf {
        subject: Subject,
        session: ProviderSession,
    },
    /// One session, and nothing about whose it is.
    Session(ProviderSession),
    /// Every session of this person.
    AllOf(Subject),
}

pub(crate) struct LogoutToken;

impl Kind for LogoutToken {
    const NAME: &'static str = "a logout token";
    const TYPES: &'static [&'static str] = &["logout+jwt", "JWT"];
    type Content = Logout;

    fn content(&self, claims: &Object, _: Now) -> Result<Logout, Error> {
        check_event(claims)?;
        check_no_nonce(claims)?;
        Ok(Logout {
            ended: ended(claims)?,
            issued_at: moment(claims.time("iat")?).ok_or_else(|| claims.unusable("iat"))?,
        })
    }
}

fn check_event(claims: &Object) -> Result<(), Error> {
    let event = claims.get("events").and_then(|events| events.get(EVENT));
    if event.is_some_and(Value::is_object) {
        return Ok(());
    }
    Err(Error::invalid("a token does not announce a logout"))
}

/// ID tokens have a nonce and logout tokens must not, so that neither passes for the other.
fn check_no_nonce(claims: &Object) -> Result<(), Error> {
    if claims.names("nonce") {
        return Err(Error::invalid("a logout token has a nonce"));
    }
    Ok(())
}

fn ended(claims: &Object) -> Result<Ended, Error> {
    let names = (
        Subject::optional(claims)?,
        ProviderSession::optional(claims)?,
    );
    match names {
        (Some(subject), Some(session)) => Ok(Ended::SessionOf { subject, session }),
        (None, Some(session)) => Ok(Ended::Session(session)),
        (Some(subject), None) => Ok(Ended::AllOf(subject)),
        (None, None) => Err(Error::invalid("a logout token names nobody")),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(value: &Value) -> Result<Logout, Error> {
        let claims = Object::from_value("a logout token", value).unwrap();
        LogoutToken.content(&claims, Now(0))
    }

    fn token(names: &Value) -> Value {
        let mut token = json!({"iat": 5, "events": {EVENT: {}}});
        for (name, value) in names.as_object().unwrap() {
            token[name] = value.clone();
        }
        token
    }

    #[test]
    fn everything_the_token_names_is_returned() {
        let both = read(&token(&json!({"sub": "u", "sid": "s"}))).unwrap();
        let Ended::SessionOf { subject, session } = both.ended else {
            panic!("both were named");
        };
        assert_eq!((subject.as_str(), session.as_str()), ("u", "s"));
        assert_eq!(Some(both.issued_at), moment(5));

        let session = read(&token(&json!({"sid": "s"}))).unwrap().ended;
        assert!(matches!(session, Ended::Session(sid) if sid.as_str() == "s"));
        let subject = read(&token(&json!({"sub": "u"}))).unwrap().ended;
        assert!(matches!(subject, Ended::AllOf(sub) if sub.as_str() == "u"));
    }

    #[test]
    fn an_unusable_name_is_an_error_even_next_to_a_good_one() {
        for wrong in [
            json!({}),
            json!({"sub": "u", "sid": "x".repeat(256)}),
            json!({"sub": "u", "sid": ""}),
            json!({"sub": "a b", "sid": "s"}),
            json!({"sub": "u", "sid": 1}),
        ] {
            assert!(read(&token(&wrong)).is_err(), "{wrong}");
        }
    }

    #[test]
    fn only_a_logout_event_without_a_nonce_counts() {
        let good = token(&json!({"sub": "u"}));
        assert!(read(&good).is_ok());
        for (name, value) in [
            ("events", json!({})),
            ("events", json!({EVENT: true})),
            ("events", json!([EVENT])),
            ("events", Value::Null),
            ("nonce", json!("n")),
            ("nonce", Value::Null),
            ("iat", json!(-1)),
        ] {
            let mut bad = good.clone();
            bad[name] = value.clone();
            assert!(read(&bad).is_err(), "{name}={value}");
        }
    }
}
