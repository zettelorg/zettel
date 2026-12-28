//! The ways to declare a wire newtype: `wire_id!` for identifiers, `wire_name!` for short
//! validated text, `wire_secret!` for secrets and `wire_bytes!` for bytes that only the server reads.
//! Each takes one line per type and always derives serde, utoipa and ts-rs together, so no such type can leave one of them, or its validation, out.
//! Text with rules of its own is in `text.rs`.

use serde::de::{Deserialize as _, Deserializer, Error as _};
use ts_rs::TS;
use unicode_normalization::UnicodeNormalization as _;
use uuid::Uuid;
use uuid::fmt::Hyphenated;

/// Why a string is not a valid `wire_name!` type; `what` names the type for the message.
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
#[must_use]
pub fn is_forbidden(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Characters that show nothing by themselves: white space, the blank Braille cell, and Unicode's
/// `Default_Ignorable_Code_Point`. Allowed next to visible ones, since emoji and several scripts
/// need joiners and variation selectors.
#[must_use]
pub fn is_invisible(c: char) -> bool {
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

/// Of the invisible ones, those that change the letters beside them and are needed for that: the joiners that emoji
/// and several scripts are written with, and the selectors of one form of a letter. Text of strangers keeps these
/// and nothing else that shows nothing.
pub(crate) fn is_joiner(c: char) -> bool {
    matches!(c, '\u{200c}' | '\u{200d}' | '\u{fe00}'..='\u{fe0f}')
}

/// `raw` without the white space around it, and as Unicode composes it (NFC): an "é" is one character, and never
/// an "e" with an accent behind it, which looks the same and would be another name. What is stored is compared as
/// it is, so a type that begins or ceases to do this needs a migration.
pub(crate) fn composed(raw: &str) -> String {
    raw.trim().nfc().collect()
}

/// Composes `raw` and checks it: 1 to `max` characters (Unicode scalar values), at least one of them
/// visible and none of them forbidden. The `pattern` in `wire_name!` says the same.
pub(crate) fn parse_name(what: &'static str, max: usize, raw: &str) -> Result<String, NameError> {
    let name = composed(raw);
    if name.chars().any(is_forbidden) {
        return Err(NameError::ControlCharacter { what });
    }
    if name.chars().all(is_invisible) {
        return Err(NameError::Empty { what });
    }
    if name.chars().count() > max {
        return Err(NameError::TooLong { what, max });
    }
    Ok(name)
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

/// Ties a type to the branded string that ts-rs renders for it. Implemented only by `branded!`.
pub trait Branded {
    type Brand: TS;
}

/// Makes a type a branded string in TypeScript, `{ "__brand": "PageId" } & string`, so that `tsc`
/// refuses a plain string, or another brand, in its place. The type itself needs
/// `#[ts(as = "<Self as crate::newtypes::Branded>::Brand")]`.
///
/// The brand exists only in the types: it is what ts-rs renders for an internally tagged enum, which
/// is why this declares one, never constructed, with the type's own name as its variant.
macro_rules! branded {
    ($name:ident) => {
        const _: () = {
            #[derive(Debug, ts_rs::TS)]
            #[ts(tag = "__brand")]
            pub enum Brand {
                $name(String),
            }

            impl crate::newtypes::Branded for $name {
                type Brand = Brand;
            }
        };
    };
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
/// In TypeScript the id is a branded string, so `tsc` refuses a `PageId` where a `UserId` is
/// expected.
macro_rules! wire_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash,
            serde::Serialize, serde::Deserialize, utoipa::ToSchema, ts_rs::TS,
        )]
        #[serde(transparent)]
        #[schema(value_type = String, format = "uuid")]
        #[ts(as = "<Self as crate::newtypes::Branded>::Brand")]
        pub struct $name(
            #[serde(deserialize_with = "crate::newtypes::hyphenated_uuid")] pub uuid::Uuid,
        );

        impl $name {
            /// A fresh id: a UUIDv7, so ids sort by the time they were made.
            #[must_use]
            pub fn generate() -> Self {
                Self(uuid::Uuid::now_v7())
            }
        }

        crate::newtypes::branded!($name);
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

/// Why a string is not a valid secret. It never repeats the string.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("this is not a valid token")]
pub struct SecretError;

/// Declares a secret made by the server: 32 random bytes, 64 lower-case hex digits on the wire.
///
/// ```ignore
/// wire_secret! {
///     /// Proves that its holder was invited.
///     InviteToken
/// }
/// ```
///
/// `Debug` hides the value, so a DTO that holds one can be logged. `expose` is the only way to
/// read it, which makes each place that does easy to find. Declare one type per use: a reset token
/// cannot be passed where an invite token is expected, in TypeScript either. Compare hashes of secrets, never two of
/// these: `==` stops at the first difference, so its duration depends on the value.
macro_rules! wire_secret {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(
            Clone, PartialEq, Eq,
            serde::Serialize, serde::Deserialize, utoipa::ToSchema, ts_rs::TS,
        )]
        #[serde(try_from = "String", into = "String")]
        #[schema(value_type = String, min_length = 64, max_length = 64, format = "secret")]
        #[ts(as = "<Self as crate::newtypes::Branded>::Brand")]
        pub struct $name(String);

        impl $name {
            /// Writes `random` the way it travels.
            #[must_use]
            pub fn from_bytes(random: &[u8; 32]) -> Self {
                Self(hex::encode(random))
            }

            /// The secret itself, to put in a link or to hash.
            #[must_use]
            pub fn expose(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = crate::newtypes::SecretError;

            fn try_from(secret: String) -> Result<Self, Self::Error> {
                if crate::newtypes::is_hex_secret(&secret) {
                    Ok(Self(secret))
                } else {
                    Err(crate::newtypes::SecretError)
                }
            }
        }

        impl From<$name> for String {
            fn from(secret: $name) -> Self {
                secret.0
            }
        }

        crate::newtypes::redacted_debug!($name);
        crate::newtypes::branded!($name);
    };
}

/// Implements a `Debug` that names the type and hides its value.
macro_rules! redacted_debug {
    ($name:ident) => {
        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(concat!(stringify!($name), "(..)"))
            }
        }
    };
}

/// Whether `raw` is 32 bytes in lower-case hex, the way every secret of the server is written.
#[must_use]
pub fn is_hex_secret(raw: &str) -> bool {
    raw.len() == 64 && raw.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Why a string is not the hex form of a `wire_bytes!` type; `what` names the type for the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("this is not {what}")]
pub struct BytesError {
    pub(crate) what: &'static str,
}

/// Declares a fixed number of bytes that say something to the server and to nobody else: lower-case hex
/// digits in JSON, two for each byte, and a branded string in TypeScript.
///
/// ```ignore
/// wire_bytes! {
///     /// One stored state of the body of a page.
///     BodyPoint { bytes: 24, digits: 48, pattern: "^[0-9a-f]{48}$", what: "a version of a page" }
/// }
/// ```
macro_rules! wire_bytes {
    ($(#[$meta:meta])* $name:ident {
        bytes: $bytes:tt,
        digits: $digits:tt,
        pattern: $pattern:literal,
        what: $what:literal $(,)?
    }) => {
        $(#[$meta])*
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, Hash,
            serde::Serialize, serde::Deserialize, utoipa::ToSchema, ts_rs::TS,
        )]
        #[serde(try_from = "String", into = "String")]
        #[schema(value_type = String, min_length = $digits, max_length = $digits, pattern = $pattern)]
        #[ts(as = "<Self as crate::newtypes::Branded>::Brand")]
        pub struct $name([u8; Self::BYTES]);

        impl $name {
            pub const BYTES: usize = $bytes;

            #[must_use]
            pub fn as_bytes(&self) -> &[u8; Self::BYTES] {
                &self.0
            }
        }

        impl From<[u8; Self::BYTES]> for $name {
            fn from(bytes: [u8; Self::BYTES]) -> Self {
                Self(bytes)
            }
        }

        impl TryFrom<String> for $name {
            type Error = crate::newtypes::BytesError;

            fn try_from(text: String) -> Result<Self, Self::Error> {
                let mut bytes = [0; Self::BYTES];
                let is_lower_case = !text.bytes().any(|byte| byte.is_ascii_uppercase());
                match hex::decode_to_slice(&text, &mut bytes) {
                    Ok(()) if is_lower_case => Ok(Self(bytes)),
                    Ok(()) | Err(_) => Err(crate::newtypes::BytesError { what: $what }),
                }
            }
        }

        impl From<$name> for String {
            fn from(value: $name) -> Self {
                hex::encode(value.0)
            }
        }

        crate::newtypes::branded!($name);
    };
}

pub(crate) use {branded, redacted_debug, wire_bytes, wire_id, wire_name, wire_secret};

#[cfg(test)]
mod tests {
    use ts_rs::Config;
    use utoipa::PartialSchema as _;

    use super::*;
    use crate::{PageId, SpaceName};

    const WHAT: &str = "space name";

    fn name(raw: &str) -> Result<String, NameError> {
        SpaceName::try_from(raw.to_owned()).map(String::from)
    }

    fn id(raw: &str) -> serde_json::Result<PageId> {
        serde_json::from_value(raw.into())
    }

    #[test]
    fn an_id_is_branded_with_its_own_name() {
        assert_eq!(
            PageId::decl(&Config::new()),
            r#"type PageId = { "__brand": "PageId" } & string;"#
        );
    }

    #[test]
    fn an_id_is_a_uuid_string_in_json_and_openapi() {
        let json = r#""00000000-0000-0000-0000-000000000000""#;
        let id: PageId = serde_json::from_str(json).unwrap();
        assert_eq!(serde_json::to_string(&id).unwrap(), json);
        let schema = serde_json::to_value(PageId::schema()).unwrap();
        assert_eq!(schema["type"], "string", "{schema}");
        assert_eq!(schema["format"], "uuid", "{schema}");
    }

    #[test]
    fn an_id_that_is_not_a_uuid_is_refused() {
        for bad in ["", "42", "../../etc", "é90b2f0-7c3a-7e4b-9a51-0242ac120002"] {
            assert!(id(bad).is_err(), "{bad}");
        }
        assert!(serde_json::from_str::<PageId>("42").is_err());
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
        let max = SpaceName::MAX_CHARS;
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

    /// They look the same, so nobody could tell which is which.
    #[test]
    fn two_spellings_are_one_name() {
        let max = SpaceName::MAX_CHARS;
        assert_eq!(name("Cafe\u{301}").as_deref(), Ok("Caf\u{e9}"));
        assert_eq!(name(&"e\u{301}".repeat(max)), Ok("\u{e9}".repeat(max)));
        // This letter gets longer.
        let two = "\u{915}\u{93c}";
        assert_eq!(name("\u{958}").as_deref(), Ok(two));
        assert_eq!(name(&"\u{958}".repeat(max / 2)), Ok(two.repeat(max / 2)));
        let too_long = NameError::TooLong { what: WHAT, max };
        assert_eq!(name(&"\u{958}".repeat(max / 2 + 1)), Err(too_long));
        // Nor does it make two letters one that only look alike.
        assert_eq!(name("\u{ff21}").as_deref(), Ok("\u{ff21}"));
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
        let schema = serde_json::to_value(SpaceName::schema()).unwrap();
        assert_eq!(schema["type"], "string", "{schema}");
        assert_eq!(schema["minLength"], 1, "{schema}");
        assert_eq!(schema["maxLength"], SpaceName::MAX_CHARS, "{schema}");
        assert_eq!(SpaceName::decl(&Config::new()), "type SpaceName = string;");
    }

    /// Every character, alone and between two letters, so the document cannot go stale.
    #[test]
    fn the_documented_pattern_accepts_what_the_server_accepts() {
        let schema = serde_json::to_value(SpaceName::schema()).unwrap();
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
