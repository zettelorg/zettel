//! Somebody, as a person or a program names them who has no id: in one word that can be one of three things.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::{DisplayName, EmailAddress, NameError};

/// What stands for whoever asks, in any case.
const ME: &str = "me";

/// What such a word means, before the database has found anybody.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PersonByWord {
    /// Whoever asks.
    Me,
    Email(EmailAddress),
    /// The one member who is called that.
    Name(DisplayName),
}

/// `me`, an email address, or the whole name of a person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(try_from = "String", into = "String")]
#[schema(value_type = String, min_length = 1, max_length = 254, format = "single-line")]
#[ts(type = "string")]
pub struct SaidPerson(PersonByWord);

impl SaidPerson {
    #[must_use]
    pub fn who(&self) -> &PersonByWord {
        &self.0
    }
}

impl TryFrom<String> for SaidPerson {
    type Error = NameError;

    /// Whatever is no address is a name. Somebody who is called `me` can still be named by their address.
    fn try_from(raw: String) -> Result<Self, NameError> {
        let word = raw.trim();
        if word.eq_ignore_ascii_case(ME) {
            return Ok(Self(PersonByWord::Me));
        }
        if let Ok(email) = EmailAddress::try_from(word.to_owned()) {
            return Ok(Self(PersonByWord::Email(email)));
        }
        DisplayName::try_from(raw).map(|name| Self(PersonByWord::Name(name)))
    }
}

impl From<SaidPerson> for String {
    fn from(SaidPerson(who): SaidPerson) -> Self {
        match who {
            PersonByWord::Me => ME.to_owned(),
            PersonByWord::Email(email) => email.into(),
            PersonByWord::Name(name) => name.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_whoever_asks_or_an_address_or_a_name() {
        let read = |text: &str| SaidPerson::try_from(text.to_owned());
        for me in ["me", " Me ", "ME"] {
            assert_eq!(read(me).unwrap().who(), &PersonByWord::Me);
        }
        let email = EmailAddress::try_from("ana@example.org".to_owned()).unwrap();
        for text in ["ana@example.org", " Ana@Example.org"] {
            let who = PersonByWord::Email(email.clone());
            assert_eq!(read(text).unwrap().who(), &who);
        }
        for text in ["Ana", "Mercy", "Ana @ home"] {
            let name = DisplayName::try_from(text.to_owned()).unwrap();
            let said = read(text).unwrap();
            assert_eq!(said.who(), &PersonByWord::Name(name));
            assert_eq!(String::from(said), text);
        }
        for wrong in ["", "  ", "a\nb", &"a".repeat(101)] {
            assert!(read(wrong).is_err(), "{wrong:?}");
        }
    }
}
