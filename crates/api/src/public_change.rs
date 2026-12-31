//! Changing a public link: what somebody makes another one, and what was there before.
//!
//! [`ChangePublicLink`] is what a request says, and [`PublicLinkEdit`] what the database does. Only what somebody has
//! changed is in it, so it undoes nothing that somebody else has decided about the rest of the link meanwhile.

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::IntoDeserializer as _};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::newtypes::{composed, is_invisible};
use crate::text::{is_single_line, wire_text};
use crate::{
    PublicLink, PublicLinkName, PublicLinkSettings, PublicReach, Replacement, Swap, Timestamp,
    WrongField,
};

wire_text! {
    /// What to call a public link, or `""` for no name.
    #[derive(Debug)]
    PublicLinkNameInput {
        what: "name of a link",
        rule: "characters on one line, or \"\" for none",
        format: "single-line",
        chars: 0..=100,
        normalize: |raw| composed(&raw),
        accept: |text| is_single_line(text) && (text.is_empty() || !text.chars().all(is_invisible)),
        read: as_str,
        typescript: (type = "string"),
    }
}

/// When a public link ends by itself: a moment such as `2027-01-31T22:59:59Z`, or `never`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ToSchema, TS)]
#[schema(value_type = String, format = "moment-or-never")]
#[ts(type = "string")]
pub struct PublicLinkEnd(pub Option<Timestamp>);

const NEVER: &str = "never";

impl Serialize for PublicLinkEnd {
    fn serialize<S: Serializer>(&self, json: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            Some(at) => at.serialize(json),
            None => json.serialize_str(NEVER),
        }
    }
}

impl<'de> Deserialize<'de> for PublicLinkEnd {
    fn deserialize<D: Deserializer<'de>>(json: D) -> Result<Self, D::Error> {
        let text = String::deserialize(json)?;
        if text == NEVER {
            return Ok(Self(None));
        }
        Timestamp::deserialize(text.into_deserializer()).map(|at| Self(Some(at)))
    }
}

/// What to change about a public link. Say one of `name`, `shows` and `ends_at`, or several: all of them are changed,
/// or none is. What is left out stays. `expected_name`, `expected_shows` and `expected_ends_at` say what may be
/// replaced, each beside the one that it is about. Left out, the last change wins.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema, TS)]
pub struct ChangePublicLink {
    /// `""` for none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub name: Option<PublicLinkNameInput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub shows: Option<PublicReach>,
    /// `never` for a link that works until somebody ends it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub ends_at: Option<PublicLinkEnd>,
    /// What `name` may replace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub expected_name: Option<PublicLinkNameInput>,
    /// What `shows` may replace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub expected_shows: Option<PublicReach>,
    /// What `ends_at` may replace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub expected_ends_at: Option<PublicLinkEnd>,
}

/// One change to a public link, of its name, of what it shows or of its end at least. `None` leaves something as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicLinkEdit {
    name: Option<Replacement<Option<PublicLinkName>>>,
    shows: Option<Replacement<PublicReach>>,
    ends_at: Option<Replacement<Option<Timestamp>>>,
}

/// What of a link has another value by now than somebody expected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublicLinkField {
    Name,
    Shows,
    EndsAt,
}

/// What there is after a change of `was`. To ask for what is there already is no change, and so always fine.
fn after<T: Clone + PartialEq>(
    was: &T,
    change: Option<&Replacement<T>>,
    field: PublicLinkField,
) -> Result<T, PublicLinkField> {
    match change {
        None => Ok(was.clone()),
        Some(Replacement { new, expected })
            if new == was || expected.as_ref().is_none_or(|it| it == was) =>
        {
            Ok(new.clone())
        }
        Some(_) => Err(field),
    }
}

impl PublicLinkEdit {
    /// When the link is to end from now on, if the change says so.
    #[must_use]
    pub fn new_end(&self) -> Option<Timestamp> {
        self.ends_at.as_ref().and_then(|change| change.new)
    }

    /// What is decided about the link after the change.
    ///
    /// # Errors
    ///
    /// Fails with what somebody else has changed meanwhile and this would replace.
    pub fn after(&self, was: &PublicLinkSettings) -> Result<PublicLinkSettings, PublicLinkField> {
        Ok(PublicLinkSettings {
            name: after(&was.name, self.name.as_ref(), PublicLinkField::Name)?,
            shows: after(&was.shows, self.shows.as_ref(), PublicLinkField::Shows)?,
            ends_at: after(&was.ends_at, self.ends_at.as_ref(), PublicLinkField::EndsAt)?,
        })
    }
}

const fn alone(field: &'static str, message: &'static str) -> WrongField {
    WrongField { field, message }
}

impl TryFrom<ChangePublicLink> for PublicLinkEdit {
    type Error = WrongField;

    fn try_from(said: ChangePublicLink) -> Result<Self, WrongField> {
        let ChangePublicLink {
            name,
            shows,
            ends_at,
            expected_name,
            expected_shows,
            expected_ends_at,
        } = said;
        let name = Replacement::read(
            name.map(Into::into),
            expected_name.map(Into::into),
            alone(
                "expected_name",
                "`expected_name` is the one that a new `name` may replace: say that as well, or leave it out",
            ),
        )?;
        let shows = Replacement::read(
            shows,
            expected_shows,
            alone(
                "expected_shows",
                "`expected_shows` is what a new `shows` may replace: say that as well, or leave it out",
            ),
        )?;
        let ends_at = Replacement::read(
            ends_at.map(|end| end.0),
            expected_ends_at.map(|end| end.0),
            alone(
                "expected_ends_at",
                "`expected_ends_at` is the one that a new `ends_at` may replace: say that as well, or leave it out",
            ),
        )?;
        if name.is_none() && shows.is_none() && ends_at.is_none() {
            return Err(alone(
                "name",
                "say what to change, with one or more of `name`, `shows` and `ends_at`",
            ));
        }
        Ok(Self {
            name,
            shows,
            ends_at,
        })
    }
}

/// All that is decided about a link, whatever is there.
impl From<PublicLinkSettings> for PublicLinkEdit {
    fn from(settings: PublicLinkSettings) -> Self {
        let PublicLinkSettings {
            name,
            shows,
            ends_at,
        } = settings;
        Self {
            name: Some(Replacement {
                new: name,
                expected: None,
            }),
            shows: Some(Replacement {
                new: shows,
                expected: None,
            }),
            ends_at: Some(Replacement {
                new: ends_at,
                expected: None,
            }),
        }
    }
}

impl From<PublicLinkNameInput> for Option<PublicLinkName> {
    fn from(input: PublicLinkNameInput) -> Self {
        PublicLinkName::try_from(input.0).ok()
    }
}

impl From<Option<PublicLinkName>> for PublicLinkNameInput {
    fn from(name: Option<PublicLinkName>) -> Self {
        Self(name.map(String::from).unwrap_or_default())
    }
}

/// A public link as it is after a change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ChangedPublicLink {
    pub link: PublicLink,
    /// What was there before, beside what the change made of it. Send it as a change to undo this one, for as long as
    /// nobody has made another change to the same. Only there if something is another one now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub was: Option<ChangePublicLink>,
}

/// The change that makes `was` again of `became`, as long as that is there. `None` if they are the same.
fn undoing(was: &PublicLinkSettings, became: &PublicLinkSettings) -> Option<ChangePublicLink> {
    fn parts<T, Said: From<T>>(swap: Option<Swap<T>>) -> (Option<Said>, Option<Said>) {
        swap.map_or((None, None), |swap| {
            let (was, became) = swap.into_parts();
            (Some(was.into()), Some(became.into()))
        })
    }
    if was == became {
        return None;
    }
    let (name, expected_name) = parts(Swap::between(was.name.clone(), became.name.clone()));
    let (shows, expected_shows) = parts(Swap::between(was.shows, became.shows));
    let end = |settings: &PublicLinkSettings| PublicLinkEnd(settings.ends_at);
    let (ends_at, expected_ends_at) = parts(Swap::between(end(was), end(became)));
    Some(ChangePublicLink {
        name,
        shows,
        ends_at,
        expected_name,
        expected_shows,
        expected_ends_at,
    })
}

impl ChangedPublicLink {
    /// `link` as it is now, which had the settings `was` before.
    #[must_use]
    pub fn new(link: PublicLink, was: &PublicLinkSettings) -> Self {
        let was = undoing(was, &link.settings);
        Self { link, was }
    }
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    ChangePublicLink::export_all(config)?;
    ChangedPublicLink::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn read(body: Value) -> Result<PublicLinkEdit, String> {
        let said: ChangePublicLink =
            serde_json::from_value(body).map_err(|error| error.to_string())?;
        PublicLinkEdit::try_from(said).map_err(|wrong| wrong.field.to_owned())
    }

    fn settings(name: Value, shows: &str, ends_at: Value) -> PublicLinkSettings {
        let settings = json!({ "name": name, "shows": shows, "ends_at": ends_at });
        serde_json::from_value(settings).unwrap()
    }

    #[test]
    fn only_what_is_said_is_changed_and_an_expected_value_has_to_be_there() {
        let day = "2027-01-31T22:59:59.999000Z";
        let was = settings(json!("Press"), "page", json!(day));
        let renamed = read(json!({ "name": "Radio", "expected_name": "Press" })).unwrap();
        assert_eq!(
            renamed.after(&was),
            Ok(settings(json!("Radio"), "page", json!(day)))
        );
        let bare = read(json!({ "name": "", "ends_at": "never" })).unwrap();
        assert_eq!(
            bare.after(&was),
            Ok(settings(Value::Null, "page", Value::Null))
        );

        for (stale, field) in [
            (
                json!({ "name": "Radio", "expected_name": "" }),
                PublicLinkField::Name,
            ),
            (
                json!({ "shows": "page_and_below", "expected_shows": "page_and_below" }),
                PublicLinkField::Shows,
            ),
            (
                json!({ "ends_at": "2028-01-01T00:00:00Z", "expected_ends_at": "never" }),
                PublicLinkField::EndsAt,
            ),
        ] {
            assert_eq!(read(stale).unwrap().after(&was), Err(field));
        }
        // It is there already, whoever did that.
        let same = read(json!({ "shows": "page", "expected_shows": "page_and_below" })).unwrap();
        assert_eq!(same.after(&was), Ok(was));
    }

    #[test]
    fn a_change_says_something_and_expects_nothing_alone() {
        assert_eq!(read(json!({})), Err("name".to_owned()));
        for (field, value) in [
            ("expected_name", "Press"),
            ("expected_shows", "page"),
            ("expected_ends_at", "never"),
        ] {
            assert_eq!(read(json!({ field: value })), Err(field.to_owned()));
        }
        for wrong in [
            json!({ "ends_at": "" }),
            json!({ "ends_at": "tomorrow" }),
            json!({ "name": "n".repeat(101) }),
        ] {
            assert!(read(wrong.clone()).is_err(), "{wrong}");
        }
    }

    #[test]
    fn what_was_there_undoes_the_change_and_nothing_since() {
        let was = settings(json!("Press"), "page_and_below", Value::Null);
        let became = settings(Value::Null, "page_and_below", json!("2027-01-31T22:59:59Z"));
        assert_eq!(undoing(&was, &was), None);
        let undo = undoing(&was, &became).unwrap();
        let said = serde_json::to_value(&undo).unwrap();
        let expected = json!({
            "name": "Press", "expected_name": "",
            "ends_at": "never", "expected_ends_at": "2027-01-31T22:59:59.000000Z",
        });
        assert_eq!(said, expected);
        let undo = PublicLinkEdit::try_from(undo).unwrap();
        assert_eq!(undo.after(&became), Ok(was.clone()));
        let since = settings(json!("Radio"), "page_and_below", Value::Null);
        assert_eq!(undo.after(&since), Err(PublicLinkField::Name));
    }
}
