//! Who signed in, as the provider sees it.

use std::fmt;
use std::time::SystemTime;

use serde_json::Value;

use crate::Error;
use crate::object::{Object, texts};

/// The standard allows a `sub` of up to 255 ASCII characters. The same goes for a `sid` here.
const MAX_ID: usize = 255;

/// The provider's name for a person (`sub`): 1 to 255 printable ASCII characters. Together with the
/// issuer it is the only thing that identifies an account.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Subject(String);

/// The provider's name for its own session (`sid`), for back-channel logout. It has the same shape
/// as a [`Subject`].
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ProviderSession(String);

fn id(claims: &Object, name: &str) -> Result<Option<String>, Error> {
    let Some(text) = claims.optional_text(name)? else {
        return Ok(None);
    };
    if text.is_empty() || text.len() > MAX_ID || !text.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(claims.unusable(name));
    }
    Ok(Some(text.to_owned()))
}

impl Subject {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn optional(claims: &Object) -> Result<Option<Self>, Error> {
        Ok(id(claims, "sub")?.map(Self))
    }

    pub(crate) fn required(claims: &Object) -> Result<Self, Error> {
        Self::optional(claims)?.ok_or_else(|| claims.unusable("sub"))
    }
}

impl ProviderSession {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// One that is there but unusable is an error. Ignoring it would mean a session that the
    /// provider can never end.
    pub(crate) fn optional(claims: &Object) -> Result<Option<Self>, Error> {
        Ok(id(claims, "sid")?.map(Self))
    }
}

/// Whether the provider vouches for an email address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmailStatus {
    /// `email_verified` is a JSON `true`.
    Verified,
    /// Anything else. authentik says so about everyone, unless it is set up otherwise.
    Unverified,
}

/// An address as the provider wrote it. It may not even be well formed.
#[derive(Clone, PartialEq, Eq)]
pub struct Email {
    pub address: String,
    pub status: EmailStatus,
}

/// The `groups` claim. The three cases mean different things: only [`Self::Of`] says which groups
/// somebody is in, and an empty list in it says "none".
#[derive(Clone, PartialEq, Eq)]
pub enum Groups {
    /// The provider says nothing about groups.
    Missing,
    /// It says something that is not a list of texts. A setting at the provider needs a look.
    Malformed,
    /// The names exactly as the provider writes them, spaces included.
    Of(Vec<String>),
}

/// The facts about a person that do not identify them. Everything in it is what the provider says,
/// not checked further.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Profile {
    pub email: Option<Email>,
    pub name: Option<String>,
    pub username: Option<String>,
    pub groups: Groups,
}

/// Somebody whose ID token was verified. There is no other way to get one.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Person {
    pub subject: Subject,
    pub session: Option<ProviderSession>,
    /// When they logged in at the provider (`auth_time`). `None` if it does not say, or not in a way that can be read:
    /// where it has to be proven, [`crate::SignIn::is_fresh`] does that.
    pub logged_in_at: Option<SystemTime>,
    pub profile: Profile,
}

/// A text that says something. Of the wrong type or blank, it counts as missing.
fn text(claims: &Object, name: &str) -> Option<String> {
    let text = claims.get(name)?.as_str()?;
    (!text.trim().is_empty()).then(|| text.to_owned())
}

fn email(claims: &Object) -> Option<Email> {
    let status = match claims.get("email_verified") {
        Some(Value::Bool(true)) => EmailStatus::Verified,
        Some(_) | None => EmailStatus::Unverified,
    };
    let address = text(claims, "email")?;
    Some(Email { address, status })
}

fn groups(claims: &Object) -> Groups {
    match claims.get("groups").map(texts) {
        None => Groups::Missing,
        Some(None) => Groups::Malformed,
        Some(Some(names)) => Groups::Of(names.into_iter().map(str::to_owned).collect()),
    }
}

impl Profile {
    /// From an ID token or from userinfo.
    pub(crate) fn read(claims: &Object) -> Self {
        Self {
            email: email(claims),
            name: text(claims, "name"),
            username: text(claims, "preferred_username"),
            groups: groups(claims),
        }
    }

    /// Whether the userinfo endpoint may know something that matters.
    pub(crate) fn is_incomplete(&self) -> bool {
        self.email.is_none() || self.groups == Groups::Missing
    }

    fn or(self, more: Self) -> Self {
        let groups = match self.groups {
            Groups::Missing => more.groups,
            known @ (Groups::Malformed | Groups::Of(_)) => known,
        };
        Self {
            email: self.email.or(more.email),
            name: self.name.or(more.name),
            username: self.username.or(more.username),
            groups,
        }
    }
}

impl Person {
    /// Fills the gaps from userinfo. Its answer has no signature, so it must be about the same
    /// subject, and it never replaces what the ID token said.
    pub(crate) fn completed_by(self, userinfo: &Object) -> Result<Self, Error> {
        if Subject::required(userinfo)? != self.subject {
            return Err(Error::invalid("its userinfo is about somebody else"));
        }
        Ok(Self {
            profile: self.profile.or(Profile::read(userinfo)),
            ..self
        })
    }
}

/// Personal data stays out of logs: these types say what they are and nothing more.
macro_rules! private {
    ($($name:ident),+) => {$(
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(concat!(stringify!($name), "(..)"))
            }
        }
    )+};
}
private!(Subject, ProviderSession, Email, Profile, Person);

impl fmt::Debug for Groups {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => f.write_str("Missing"),
            Self::Malformed => f.write_str("Malformed"),
            Self::Of(names) => write!(f, "Of({} groups)", names.len()),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn claims(value: &Value) -> Object {
        Object::from_value("a token", value).unwrap()
    }

    fn of(names: &[&str]) -> Groups {
        Groups::Of(names.iter().map(|&name| name.to_owned()).collect())
    }

    #[test]
    fn a_subject_is_1_to_255_printable_ascii_characters() {
        let read = |sub: Value| Subject::required(&claims(&json!({ "sub": sub })));
        assert_eq!(read(json!("u|1")).unwrap().as_str(), "u|1");
        assert!(read(json!("x".repeat(255))).is_ok());
        for wrong in [
            json!(""),
            json!("x".repeat(256)),
            json!("a b"),
            json!("a\n"),
            json!("é"),
            json!(1),
            Value::Null,
        ] {
            assert!(read(wrong.clone()).is_err(), "{wrong}");
        }
    }

    #[test]
    fn an_unusable_session_is_an_error_and_not_a_missing_one() {
        let read = |value: Value| ProviderSession::optional(&claims(&value));
        assert_eq!(read(json!({})), Ok(None));
        assert_eq!(read(json!({"sid": "s"})).unwrap().unwrap().as_str(), "s");
        for wrong in [json!(""), json!("x".repeat(256)), json!("a\u{0}"), json!(7)] {
            assert!(read(json!({ "sid": wrong })).is_err(), "{wrong}");
        }
    }

    #[test]
    fn missing_malformed_and_empty_groups_are_different() {
        let read = |value: Value| groups(&claims(&value));
        assert_eq!(read(json!({})), Groups::Missing);
        assert_eq!(read(json!({"groups": null})), Groups::Missing);
        assert_eq!(read(json!({"groups": "admins"})), Groups::Malformed);
        assert_eq!(read(json!({"groups": ["a", 1]})), Groups::Malformed);
        assert_eq!(read(json!({"groups": {"a": 1}})), Groups::Malformed);
        assert_eq!(read(json!({"groups": []})), of(&[]));
        // A name that only looks like another one is another one.
        let exact = json!({"groups": [" admins", "admins ", "Admins"]});
        assert_eq!(read(exact), of(&[" admins", "admins ", "Admins"]));
    }

    #[test]
    fn only_a_json_true_verifies_an_address() {
        let status = |value: Value| {
            let it = claims(&json!({"email": "a@b.test", "email_verified": value}));
            email(&it).unwrap().status
        };
        assert_eq!(status(json!(true)), EmailStatus::Verified);
        for not in [json!(false), json!("true"), json!(1), Value::Null] {
            assert_eq!(status(not.clone()), EmailStatus::Unverified, "{not}");
        }
    }

    #[test]
    fn blank_and_malformed_facts_count_as_missing() {
        let it = claims(&json!({"email": 1, "name": "  ", "preferred_username": "ana"}));
        let profile = Profile::read(&it);
        assert!(profile.email.is_none() && profile.name.is_none());
        assert_eq!(profile.username.as_deref(), Some("ana"));
    }

    #[test]
    fn userinfo_fills_gaps_for_the_same_subject_only() {
        let person = |value: &Value| Person {
            subject: Subject::required(&claims(value)).unwrap(),
            session: None,
            logged_in_at: None,
            profile: Profile::read(&claims(value)),
        };
        let thin = person(&json!({"sub": "u1", "name": "Ana"}));
        assert!(thin.profile.is_incomplete());
        let more = json!({"sub": "u1", "name": "Eve", "email": "a@b.test",
            "email_verified": true, "groups": ["g"]});
        let full = thin.clone().completed_by(&claims(&more)).unwrap();
        assert_eq!(full.profile.name.as_deref(), Some("Ana"), "the token wins");
        assert_eq!(
            full.profile.email.as_ref().unwrap().status,
            EmailStatus::Verified
        );
        assert_eq!(full.profile.groups, of(&["g"]));
        assert!(!full.profile.is_incomplete());

        // An address and whether it is verified always come from the same place.
        let address = person(&json!({"sub": "u1", "email": "x@b.test"}));
        let full = address.completed_by(&claims(&more)).unwrap();
        assert_eq!(full.profile.email.unwrap().status, EmailStatus::Unverified);

        for other in [json!({"sub": "u2"}), json!({}), json!({"sub": 1})] {
            assert!(
                thin.clone().completed_by(&claims(&other)).is_err(),
                "{other}"
            );
        }
    }

    #[test]
    fn debug_shows_no_personal_data() {
        let it = json!({"sub": "u1", "sid": "s1", "email": "ana@b.test", "name": "Ana",
            "groups": ["staff"]});
        let it = claims(&it);
        let person = Person {
            subject: Subject::required(&it).unwrap(),
            session: ProviderSession::optional(&it).unwrap(),
            logged_in_at: None,
            profile: Profile::read(&it),
        };
        let text = format!(
            "{person:?} {:?} {:?} {:?} {:?}",
            person.subject, person.session, person.profile, person.profile.groups
        );
        for private in ["u1", "s1", "ana", "Ana", "staff"] {
            assert!(!text.contains(private), "{text}");
        }
    }
}
