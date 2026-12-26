//! What tokens of every kind must say before they count. ID tokens and logout tokens are read by
//! [`read`] alone and only differ in their [`Kind`].

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::Error;
use crate::jwt::Verified;
use crate::object::Object;

/// How far the provider's clock may be off. Give the times of a token as much room.
pub const CLOCK_SKEW: Duration = Duration::from_secs(SKEW.unsigned_abs());
const SKEW: i64 = 60;

/// When tokens are read, in seconds since 1970.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Now(pub(crate) i64);

/// Who a token must come from and be for, and when it is read.
#[derive(Clone, Copy)]
pub(crate) struct Expected<'a> {
    pub(crate) issuer: &'a str,
    pub(crate) client_id: &'a str,
    /// Audiences that may stand next to ours.
    pub(crate) other_audiences: &'a [String],
    pub(crate) now: Now,
}

/// A kind of token: how it calls itself, and what it says beyond the common claims.
pub(crate) trait Kind {
    /// For errors: "an ID token".
    const NAME: &'static str;
    /// The `typ` headers it may have. It may also have none.
    const TYPES: &'static [&'static str];
    type Content;

    fn content(&self, claims: &Object, now: Now) -> Result<Self::Content, Error>;
}

/// Checks everything about a token whose signature is right.
pub(crate) fn read<K: Kind>(
    token: &Verified,
    kind: &K,
    expected: Expected<'_>,
) -> Result<K::Content, Error> {
    check_type::<K>(token.kind())?;
    let claims = Object::read(K::NAME, token.payload())?;
    check_issuer(&claims, expected.issuer)?;
    check_audience(&claims, expected)?;
    check_expiry(&claims, expected.now)?;
    expected
        .now
        .check_not_ahead(claims.time("iat")?, "issue time")?;
    if let Some(start) = claims.optional_time("nbf")? {
        expected.now.check_not_ahead(start, "start time")?;
    }
    kind.content(&claims, expected.now)
}

fn wrong(what: &str) -> Error {
    Error::Invalid(format!("a token has a wrong {what}"))
}

fn check_type<K: Kind>(found: Option<&str>) -> Result<(), Error> {
    let fits = |typ: &str| K::TYPES.iter().any(|one| one.eq_ignore_ascii_case(typ));
    if found.is_none_or(fits) {
        return Ok(());
    }
    Err(Error::Invalid(format!("a token is not {}", K::NAME)))
}

/// Character for character, a final `/` included.
fn check_issuer(claims: &Object, issuer: &str) -> Result<(), Error> {
    if claims.text("iss")? == issuer {
        return Ok(());
    }
    Err(wrong("issuer"))
}

/// The token must be for us, and for nobody else unless the settings name them. If it is for
/// several, or names the client that asked for it (`azp`), that must be us.
fn check_audience(claims: &Object, expected: Expected<'_>) -> Result<(), Error> {
    let audiences = match claims.optional_text("aud") {
        Ok(one) => vec![one.ok_or_else(|| claims.unusable("aud"))?],
        Err(_) => claims.optional_texts("aud")?.unwrap_or_default(),
    };
    let ours = |one: &str| one == expected.client_id;
    let known = |one: &str| ours(one) || expected.other_audiences.iter().any(|other| other == one);
    if !audiences.iter().any(|one| ours(one)) || !audiences.iter().all(|one| known(one)) {
        return Err(wrong("audience"));
    }
    match claims.optional_text("azp")? {
        Some(party) if !ours(party) => Err(wrong("authorized party")),
        None if audiences.len() > 1 => Err(claims.unusable("azp")),
        Some(_) | None => Ok(()),
    }
}

fn check_expiry(claims: &Object, now: Now) -> Result<(), Error> {
    if claims.time("exp")? > now.0 - SKEW {
        return Ok(());
    }
    Err(wrong(
        "expiry: it is over. Compare the clocks of both servers",
    ))
}

impl Now {
    pub(crate) fn from_system() -> Result<Self, Error> {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|since| i64::try_from(since.as_secs()).ok())
            .map(Self)
            .ok_or_else(|| Error::invalid("the clock of this server is wrong"))
    }

    /// Refuses a time in the future.
    pub(crate) fn check_not_ahead(self, time: i64, what: &str) -> Result<(), Error> {
        if time <= self.0 + SKEW {
            return Ok(());
        }
        Err(wrong(&format!(
            "{what}: it is in the future. Compare the clocks of both servers"
        )))
    }
}

/// A time claim as the rest of the program writes times. `None` before 1970.
pub(crate) fn moment(seconds: i64) -> Option<SystemTime> {
    UNIX_EPOCH.checked_add(Duration::from_secs(u64::try_from(seconds).ok()?))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const NOW: i64 = 1_800_000_000;

    fn claims(value: &Value) -> Object {
        Object::from_value("a token", value).unwrap()
    }

    fn audience(value: &Value, others: &[String]) -> Result<(), Error> {
        let expected = Expected {
            issuer: "https://auth.example.test/",
            client_id: "zettel",
            other_audiences: others,
            now: Now(NOW),
        };
        check_audience(&claims(value), expected)
    }

    #[test]
    fn the_issuer_is_compared_character_for_character() {
        let issuer = "https://auth.example.test/";
        assert!(check_issuer(&claims(&json!({ "iss": issuer })), issuer).is_ok());
        for wrong in [
            json!("https://auth.example.test"),
            json!("https://auth.example.test//"),
            json!("https://AUTH.example.test/"),
            json!("https://evil.test/"),
            json!([issuer]),
            Value::Null,
        ] {
            let error = check_issuer(&claims(&json!({ "iss": wrong })), issuer);
            assert!(error.is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_token_is_for_us_alone() {
        assert!(audience(&json!({"aud": "zettel"}), &[]).is_ok());
        assert!(audience(&json!({"aud": ["zettel"]}), &[]).is_ok());
        assert!(audience(&json!({"aud": "zettel", "azp": "zettel"}), &[]).is_ok());
        for wrong in [
            json!({}),
            json!({"aud": null}),
            json!({"aud": 1}),
            json!({"aud": []}),
            json!({"aud": "other"}),
            json!({"aud": "Zettel"}),
            json!({"aud": ["zettel", 1]}),
            json!({"aud": ["zettel", "other"]}),
            json!({"aud": ["zettel", "other"], "azp": "zettel"}),
            json!({"aud": "zettel", "azp": "other"}),
            json!({"aud": "zettel", "azp": 1}),
        ] {
            assert!(audience(&wrong, &[]).is_err(), "{wrong}");
        }
    }

    #[test]
    fn other_audiences_must_be_configured_and_the_token_requested_by_us() {
        let others = ["api".to_owned()];
        let good = json!({"aud": ["zettel", "api"], "azp": "zettel"});
        assert!(audience(&good, &others).is_ok());
        for wrong in [
            json!({"aud": ["zettel", "api"]}),
            json!({"aud": ["zettel", "api"], "azp": "api"}),
            json!({"aud": ["zettel", "api", "third"], "azp": "zettel"}),
            json!({"aud": "api", "azp": "zettel"}),
        ] {
            assert!(audience(&wrong, &others).is_err(), "{wrong}");
        }
    }

    #[test]
    fn times_hold_up_to_the_edge_of_the_skew() {
        let expiry = |at: i64| check_expiry(&claims(&json!({ "exp": at })), Now(NOW));
        assert!(expiry(NOW - 59).is_ok());
        assert!(expiry(NOW - 60).is_err());
        assert!(expiry(i64::MIN).is_err());
        assert!(check_expiry(&claims(&json!({})), Now(NOW)).is_err());
        assert!(check_expiry(&claims(&json!({"exp": "soon"})), Now(NOW)).is_err());

        let ahead = |at: i64| Now(NOW).check_not_ahead(at, "issue time");
        assert!(ahead(NOW + 60).is_ok());
        assert!(ahead(NOW + 61).is_err());
        assert!(ahead(i64::MAX).is_err());
        assert_eq!(CLOCK_SKEW.as_secs(), 60);
    }

    #[test]
    fn times_before_1970_are_none() {
        assert_eq!(moment(-1), None);
        assert_eq!(moment(1), UNIX_EPOCH.checked_add(Duration::from_secs(1)));
    }
}
