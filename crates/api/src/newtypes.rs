//! The two ways to declare a wire newtype: [`wire_id!`] for identifiers and [`wire_name!`] for
//! short validated text. Each takes one line per type and always derives serde, utoipa and ts-rs
//! together, so no id or name can leave one of them, or its validation, out.

use serde::de::{Deserialize as _, Deserializer, Error as _};
use ts_rs::TS;
use uuid::Uuid;
use uuid::fmt::Hyphenated;

/// Why a string is not a valid [`wire_name!`] type; `what` names the type for the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NameError {
    #[error("{what} must not be empty")]
    Empty { what: &'static str },
    #[error("{what} must be at most {max} characters")]
    TooLong { what: &'static str, max: usize },
    #[error(
        "{what} must not contain control characters, line separators or text direction overrides"
    )]
    ControlCharacter { what: &'static str },
}

/// Characters no name may contain. Postgres cannot store a NUL in `text` at all; the other control
/// characters and separators break anything that shows a name on one line, and the direction
/// embeddings, overrides and isolates let a name reorder the text around it.
fn is_forbidden(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Characters that show nothing by themselves: white space, the blank Braille cell, and Unicode's
/// `Default_Ignorable_Code_Point`. Allowed next to visible ones, since emoji and several scripts
/// need joiners and variation selectors.
fn is_invisible(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '\u{ad}'
                | '\u{34f}'
                | '\u{61c}'
                | '\u{115f}'..='\u{1160}'
                | '\u{17b4}'..='\u{17b5}'
                | '\u{180b}'..='\u{180f}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2060}'..='\u{206f}'
                | '\u{2800}'
                | '\u{3164}'
                | '\u{fe00}'..='\u{fe0f}'
                | '\u{feff}'
                | '\u{ffa0}'
                | '\u{fff0}'..='\u{fff8}'
                | '\u{1bca0}'..='\u{1bca3}'
                | '\u{1d173}'..='\u{1d17a}'
                | '\u{e0000}'..='\u{e0fff}'
        )
}

/// Trims `raw` and checks it: 1 to `max` characters (Unicode scalar values), at least one of them
/// visible and none of them forbidden. The `pattern` in [`wire_name!`] says the same.
pub(crate) fn parse_name(what: &'static str, max: usize, raw: &str) -> Result<String, NameError> {
    let trimmed = raw.trim();
    if trimmed.chars().any(is_forbidden) {
        return Err(NameError::ControlCharacter { what });
    }
    if trimmed.chars().all(is_invisible) {
        return Err(NameError::Empty { what });
    }
    if trimmed.chars().count() > max {
        return Err(NameError::TooLong { what, max });
    }
    Ok(trimmed.to_owned())
}

/// Reads an id: a UUID with hyphens, in either case. The `uuid` crate alone would also take the
/// forms without hyphens, in braces and with a `urn:uuid:` prefix, which the UI's `parseId` refuses.
pub(crate) fn hyphenated_uuid<'de, D: Deserializer<'de>>(json: D) -> Result<Uuid, D::Error> {
    let id = String::deserialize(json)?;
    // The only form of this length.
    if id.len() != Hyphenated::LENGTH {
        return Err(D::Error::custom("an id must be a hyphenated UUID"));
    }
    Uuid::try_parse(&id).map_err(D::Error::custom)
}

/// Ties an id declared with [`wire_id!`] to the type ts-rs renders for it. Implemented only by
/// that macro.
pub trait WireId {
    type Brand: TS;
}

/// Declares an id: a UUID in a string on the wire, checked when it is deserialized.
///
/// ```ignore
/// wire_id! {
///     /// Identity of a page.
///     PageId
/// }
/// ```
///
/// In TypeScript the id is a branded string, `{ "__brand": "PageId" } & string`, so `tsc` refuses a
/// `PageId` where a `UserId` is expected, and refuses a plain string for either. The brand exists
/// only in the types: it is what ts-rs renders for an internally tagged enum, which is why the
/// macro declares one, never constructed, with the id's own name as its variant.
macro_rules! wire_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash,
            serde::Serialize, serde::Deserialize, utoipa::ToSchema, ts_rs::TS,
        )]
        #[serde(transparent)]
        #[schema(value_type = String, format = "uuid")]
        #[ts(as = "<Self as crate::newtypes::WireId>::Brand")]
        pub struct $name(
            #[serde(deserialize_with = "crate::newtypes::hyphenated_uuid")] pub uuid::Uuid,
        );

        const _: () = {
            #[derive(Debug, ts_rs::TS)]
            #[ts(tag = "__brand")]
            pub enum Brand {
                $name(String),
            }

            impl crate::newtypes::WireId for $name {
                type Brand = Brand;
            }
        };
    };
}

/// Declares a validated single-line text: trimmed, 1 to `max` characters, at least one of them
/// visible, and no control characters, line separators or text direction overrides.
///
/// ```ignore
/// wire_name! {
///     /// What a workspace is called.
///     WorkspaceName, "workspace name", max = 100
/// }
/// ```
///
/// Validation runs in `Deserialize` (via `try_from`), so a handler that receives one never checks
/// it again. The OpenAPI component is built from the same `max`, with a `pattern` for the characters;
/// a test here holds the pattern to the Rust check for every character there is. It is slightly
/// stricter than the server, which trims before it checks. In TypeScript the type is an alias of
/// `string`, because the server does the checking. DTO fields need no attributes.
macro_rules! wire_name {
    ($(#[$meta:meta])* $name:ident, $what:literal, max = $max:tt) => {
        $(#[$meta])*
        #[derive(
            Debug, Clone, PartialEq, Eq, Hash,
            serde::Serialize, serde::Deserialize, utoipa::ToSchema, ts_rs::TS,
        )]
        #[serde(try_from = "String", into = "String")]
        #[schema(
            value_type = String,
            min_length = 1,
            max_length = $max,
            // Allowed characters around at least one that is also visible.
            pattern = r"^[^\u0000-\u001F\u007F-\u009F\u2028-\u202E\u2066-\u2069]*[^\s\u0000-\u001F\u007F-\u009F\u00AD\u034F\u061C\u115F\u1160\u17B4\u17B5\u180B-\u180F\u200B-\u200F\u2028-\u202E\u2060-\u206F\u2800\u3164\uFE00-\uFE0F\uFEFF\uFFA0\uFFF0-\uFFF8\u{1BCA0}-\u{1BCA3}\u{1D173}-\u{1D17A}\u{E0000}-\u{E0FFF}][^\u0000-\u001F\u007F-\u009F\u2028-\u202E\u2066-\u2069]*$",
        )]
        #[ts(type = "string")]
        pub struct $name(String);

        impl $name {
            /// Upper bound, in characters (Unicode scalar values).
            pub const MAX_CHARS: usize = $max;

            /// The validated text.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = crate::newtypes::NameError;

            fn try_from(raw: String) -> Result<Self, Self::Error> {
                crate::newtypes::parse_name($what, Self::MAX_CHARS, &raw).map(Self)
            }
        }

        impl From<$name> for String {
            fn from(name: $name) -> Self {
                name.0
            }
        }
    };
}

pub(crate) use {wire_id, wire_name};

#[cfg(test)]
mod tests {
    use ts_rs::Config;
    use utoipa::PartialSchema as _;

    use super::*;
    use crate::{ItemId, ItemName};

    const WHAT: &str = "item name";

    fn name(raw: &str) -> Result<String, NameError> {
        ItemName::try_from(raw.to_owned()).map(String::from)
    }

    fn id(raw: &str) -> serde_json::Result<ItemId> {
        serde_json::from_value(raw.into())
    }

    #[test]
    fn an_id_is_branded_with_its_own_name() {
        assert_eq!(
            ItemId::decl(&Config::new()),
            r#"type ItemId = { "__brand": "ItemId" } & string;"#
        );
    }

    #[test]
    fn an_id_is_a_uuid_string_in_json_and_openapi() {
        let json = r#""00000000-0000-0000-0000-000000000000""#;
        let id: ItemId = serde_json::from_str(json).unwrap();
        assert_eq!(serde_json::to_string(&id).unwrap(), json);
        let schema = serde_json::to_value(ItemId::schema()).unwrap();
        assert_eq!(schema["type"], "string", "{schema}");
        assert_eq!(schema["format"], "uuid", "{schema}");
    }

    #[test]
    fn an_id_that_is_not_a_uuid_is_refused() {
        for bad in ["", "42", "../../etc", "é90b2f0-7c3a-7e4b-9a51-0242ac120002"] {
            assert!(id(bad).is_err(), "{bad}");
        }
        assert!(serde_json::from_str::<ItemId>("42").is_err());
    }

    /// The same cases as `parseId` in `web/src/api/boundary.test.ts`.
    #[test]
    fn an_id_has_exactly_one_form() {
        let good = "0190b2f0-7c3a-7e4b-9a51-0242ac120002";
        let parsed = id(good).unwrap();
        assert_eq!(id(&good.to_uppercase()).unwrap(), parsed);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{good}\"")
        );
        for bad in [
            good.replace('-', ""),
            format!("{{{good}}}"),
            format!("urn:uuid:{good}"),
            format!(" {good}"),
        ] {
            assert!(id(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_name_is_trimmed_and_bounded() {
        let max = ItemName::MAX_CHARS;
        assert_eq!(name("  a b \n").as_deref(), Ok("a b"));
        assert!(name(&"é".repeat(max)).is_ok());
        assert_eq!(
            name(&"é".repeat(max + 1)),
            Err(NameError::TooLong { what: WHAT, max })
        );
        for blank in ["", " \t "] {
            assert_eq!(name(blank), Err(NameError::Empty { what: WHAT }));
        }
    }

    #[test]
    fn a_name_with_a_control_character_is_refused() {
        for bad in [
            "a\0b",
            "\0",
            "a\nb",
            "a\tb",
            "a\u{1b}b",
            "a\u{7f}",
            "a\u{85}b",
            "a\u{2028}b",
            "a\u{2029}b",
            "a\u{202e}b",
            "a\u{2066}b",
        ] {
            assert_eq!(
                name(bad),
                Err(NameError::ControlCharacter { what: WHAT }),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn a_name_of_invisible_characters_only_is_empty() {
        for blank in [
            "\u{200b}",
            "\u{200d}\u{fe0f}",
            "\u{3164}",
            "\u{2800} \u{feff}",
        ] {
            assert_eq!(
                name(blank),
                Err(NameError::Empty { what: WHAT }),
                "{blank:?}"
            );
        }
    }

    #[test]
    fn joiners_and_direction_marks_beside_visible_text_are_kept() {
        for good in [
            "👩\u{200d}💻 notes",
            "👩\u{200d}💻",
            "❤\u{fe0f}",
            "می\u{200c}خواهم",
            "שלום\u{200f}!",
        ] {
            assert_eq!(name(good).as_deref(), Ok(good));
        }
    }

    #[test]
    fn a_name_is_documented_with_its_own_limits() {
        let schema = serde_json::to_value(ItemName::schema()).unwrap();
        assert_eq!(schema["type"], "string", "{schema}");
        assert_eq!(schema["minLength"], 1, "{schema}");
        assert_eq!(schema["maxLength"], ItemName::MAX_CHARS, "{schema}");
        assert_eq!(ItemName::decl(&Config::new()), "type ItemName = string;");
    }

    /// Every character, alone and between two letters, so the document cannot go stale.
    #[test]
    fn the_documented_pattern_accepts_what_the_server_accepts() {
        let schema = serde_json::to_value(ItemName::schema()).unwrap();
        let pattern = regex::Regex::new(schema["pattern"].as_str().unwrap()).unwrap();
        for c in char::MIN..=char::MAX {
            let alone = c.to_string();
            // The server trims these before it looks at them.
            if alone.trim().is_empty() {
                assert!(!pattern.is_match(&alone), "{c:?}");
                continue;
            }
            assert_eq!(pattern.is_match(&alone), name(&alone).is_ok(), "{c:?}");
            let inside = format!("a{c}b");
            assert_eq!(pattern.is_match(&inside), name(&inside).is_ok(), "{c:?}");
        }
        assert!(!pattern.is_match(""));
    }
}
