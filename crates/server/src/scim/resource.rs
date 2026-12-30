//! What a provider writes about people and groups, and what this server takes of it (RFC 7643). It is written by a program
//! that may be wrong, so all of it is read into this server's own types first.

use serde::Deserialize;
use serde_json::{Map, Value};
use zettel_api::{DisplayName, EmailAddress};

/// Why something is not taken, in the words of the standard (`scimType`) and for whoever sets the provider up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Unusable {
    pub(super) kind: &'static str,
    pub(super) detail: &'static str,
}

pub(super) const fn unusable(kind: &'static str, detail: &'static str) -> Unusable {
    Unusable { kind, detail }
}

const NOT_ONE: Unusable = unusable("invalidSyntax", "this is not a resource of SCIM 2.0");
pub(super) const NO_SUBJECT: Unusable = unusable(
    "invalidValue",
    "externalId has to be what the provider calls the person in its ID tokens (`sub`): 1 to 255 visible ASCII characters",
);
const NO_USER_NAME: Unusable = unusable(
    "invalidValue",
    "userName has at most 255 characters on one line",
);
const NO_ID: Unusable = unusable(
    "invalidValue",
    "the externalId of a group has at most 255 characters on one line",
);
pub(super) const NO_NAME: Unusable = unusable(
    "invalidValue",
    "a group needs a displayName of 1 to 500 characters on one line",
);

/// The names of attributes do not depend on capital letters (RFC 7643, 2.1).
fn small_letters(value: Value) -> Value {
    match value {
        Value::Object(fields) => {
            let fields = fields.into_iter();
            Value::Object(
                fields
                    .map(|(name, value)| (name.to_ascii_lowercase(), small_letters(value)))
                    .collect::<Map<_, _>>(),
            )
        }
        Value::Array(all) => Value::Array(all.into_iter().map(small_letters).collect()),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => value,
    }
}

pub(super) fn read<T: for<'de> Deserialize<'de>>(value: Value) -> Result<T, Unusable> {
    serde_json::from_value(small_letters(value)).map_err(|_problem| NOT_ONE)
}

/// Some providers write it as text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub(super) enum Flag {
    Said(bool),
    Written(Word),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub(super) enum Word {
    #[serde(alias = "true", alias = "TRUE")]
    True,
    #[serde(alias = "false", alias = "FALSE")]
    False,
}

impl Flag {
    pub(super) fn is_on(self) -> bool {
        match self {
            Self::Said(on) => on,
            Self::Written(word) => word == Word::True,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub(super) struct NameIn {
    pub(super) formatted: Option<String>,
    pub(super) givenname: Option<String>,
    pub(super) familyname: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(super) struct EmailIn {
    pub(super) value: Option<String>,
    pub(super) primary: Option<Flag>,
}

/// A person as they are sent, or the parts of one that are to change.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub(super) struct PersonIn {
    pub(super) externalid: Option<String>,
    pub(super) username: Option<String>,
    pub(super) displayname: Option<String>,
    pub(super) name: Option<NameIn>,
    pub(super) emails: Option<Vec<EmailIn>>,
    pub(super) active: Option<Flag>,
}

/// What this server keeps of a person. A part that was not sent is `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PersonParts {
    pub(super) subject: Option<String>,
    pub(super) user_name: Option<String>,
    pub(super) name: Option<DisplayName>,
    pub(super) email: Option<EmailAddress>,
    pub(super) is_active: Option<bool>,
}

fn says(text: Option<&str>) -> Option<&str> {
    text.map(str::trim).filter(|text| !text.is_empty())
}

impl PersonIn {
    /// The first of these that says something: what the provider shows them as, their name in one piece or in two, and
    /// what they sign in with.
    fn called(&self) -> Option<DisplayName> {
        let name = self.name.as_ref();
        let formatted = name.and_then(|name| says(name.formatted.as_deref()));
        let parts = name.map(|name| {
            let parts = [&name.givenname, &name.familyname];
            let parts = parts.into_iter().filter_map(|part| says(part.as_deref()));
            parts.collect::<Vec<_>>().join(" ")
        });
        [
            says(self.displayname.as_deref()),
            formatted,
            says(parts.as_deref()),
            says(self.username.as_deref()),
        ]
        .into_iter()
        .flatten()
        .find_map(|name| DisplayName::try_from(name.to_owned()).ok())
    }

    /// The first address if none is marked. One that no account can have counts as none.
    fn address(&self) -> Option<EmailAddress> {
        let all = self.emails.as_deref()?;
        let marked = all.iter().find(|it| it.primary.is_some_and(Flag::is_on));
        let address = marked.or(all.first())?.value.clone()?;
        EmailAddress::try_from(address).ok()
    }

    pub(super) fn parts(&self) -> Result<PersonParts, Unusable> {
        let subject = says(self.externalid.as_deref()).map(str::to_owned);
        let is_subject =
            |text: &String| text.len() <= 255 && text.bytes().all(|b| b.is_ascii_graphic());
        if subject.as_ref().is_some_and(|text| !is_subject(text)) {
            return Err(NO_SUBJECT);
        }
        let user_name = says(self.username.as_deref());
        if user_name
            .is_some_and(|text| text.chars().count() > 255 || text.chars().any(char::is_control))
        {
            return Err(NO_USER_NAME);
        }
        Ok(PersonParts {
            subject,
            user_name: user_name.map(str::to_owned),
            name: self.called(),
            email: self.address(),
            is_active: self.active.map(Flag::is_on),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(super) struct MemberIn {
    pub(super) value: String,
}

/// A group as it is sent, or the parts of one that are to change.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub(super) struct GroupIn {
    pub(super) externalid: Option<String>,
    pub(super) displayname: Option<String>,
    pub(super) members: Option<Vec<MemberIn>>,
}

impl GroupIn {
    /// The provider's id for it.
    pub(super) fn known_as(&self) -> Result<Option<String>, Unusable> {
        let Some(id) = says(self.externalid.as_deref()) else {
            return Ok(None);
        };
        if id.chars().count() > 255 || id.chars().any(char::is_control) {
            return Err(NO_ID);
        }
        Ok(Some(id.to_owned()))
    }

    /// What the provider calls it, letter by letter as in its ID tokens.
    pub(super) fn called(&self) -> Result<Option<String>, Unusable> {
        let Some(name) = says(self.displayname.as_deref()) else {
            return Ok(None);
        };
        if name.chars().count() > 500 || name.chars().any(char::is_control) {
            return Err(NO_NAME);
        }
        Ok(Some(name.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn person(value: Value) -> PersonParts {
        read::<PersonIn>(value).unwrap().parts().unwrap()
    }

    /// As the default mapping of authentik 2026.11 makes it.
    #[test]
    fn a_person_of_authentik_is_understood() {
        let sent = json!({
            "schemas": ["urn:ietf:params:scim:schemas:core:2.0:User"],
            "externalId": "8f3c", "userName": "ana", "displayName": "Ana Baker", "active": true,
            "name": { "formatted": "Ana Baker", "givenName": "Ana", "familyName": "Baker" },
            "emails": [{ "value": "ana@example.org", "type": "other", "primary": true }],
        });
        let it = person(sent);
        assert_eq!(it.subject.as_deref(), Some("8f3c"));
        assert_eq!(it.user_name.as_deref(), Some("ana"));
        assert_eq!(it.name.unwrap().as_str(), "Ana Baker");
        assert_eq!(it.email.unwrap().as_str(), "ana@example.org");
        assert_eq!(it.is_active, Some(true));
    }

    #[test]
    fn capital_letters_and_missing_parts_do_no_harm() {
        let it = person(json!({ "ACTIVE": "False", "username": "ana", "emails": [], "title": 3 }));
        assert_eq!(
            (it.is_active, it.email, it.subject),
            (Some(false), None, None)
        );
        assert_eq!(it.name.unwrap().as_str(), "ana");
        let it = person(json!({ "name": { "givenName": "Ana", "familyName": " " } }));
        assert_eq!(it.name.unwrap().as_str(), "Ana");
        let two = json!([{ "value": "not one" }, { "value": "b@example.org", "primary": true }]);
        let it = person(json!({ "emails": two }));
        assert_eq!(it.email.unwrap().as_str(), "b@example.org");
        assert!(
            person(json!({ "emails": [{ "value": "not one" }] }))
                .email
                .is_none()
        );
    }

    #[test]
    fn what_cannot_be_a_subject_or_a_resource_is_refused() {
        for bad in ["a b", "é", &"x".repeat(256)] {
            let sent = read::<PersonIn>(json!({ "externalId": bad })).unwrap();
            assert_eq!(sent.parts(), Err(NO_SUBJECT), "{bad}");
        }
        for bad in [
            json!([]),
            json!("x"),
            json!({ "active": "perhaps" }),
            json!({ "emails": 1 }),
        ] {
            assert!(read::<PersonIn>(bad.clone()).is_err(), "{bad}");
        }
        let long = read::<GroupIn>(json!({ "displayName": "é".repeat(501) })).unwrap();
        assert_eq!(long.called(), Err(NO_NAME));
    }
}
