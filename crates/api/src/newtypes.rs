//! [`wire_name!`] declares a wire newtype for short validated text in one line, so that no name
//! type can leave its validation out.

/// Why a string is not a valid [`wire_name!`] type; `what` names the type for the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NameError {
    #[error("{what} must not be empty")]
    Empty { what: &'static str },
    #[error("{what} must be at most {max} characters")]
    TooLong { what: &'static str, max: usize },
    #[error("{what} must not contain control characters")]
    ControlCharacter { what: &'static str },
}

/// Trims `raw` and checks it: 1 to `max` characters (Unicode scalar values), none of them a
/// control character. Postgres cannot store a NUL in `text` at all, and the others (newlines,
/// escapes) break anything that shows a name on one line.
pub(crate) fn parse_name(what: &'static str, max: usize, raw: &str) -> Result<String, NameError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(NameError::Empty { what });
    }
    if trimmed.chars().any(char::is_control) {
        return Err(NameError::ControlCharacter { what });
    }
    if trimmed.chars().count() > max {
        return Err(NameError::TooLong { what, max });
    }
    Ok(trimmed.to_owned())
}

/// Declares a validated single-line text: trimmed, 1 to `max` characters, no control characters.
///
/// ```ignore
/// wire_name! {
///     /// What a workspace is called.
///     WorkspaceName, "workspace name", max = 100
/// }
/// ```
///
/// Validation runs in `Deserialize` (via `try_from`), so a handler that receives one never checks
/// it again. It is a plain string to TypeScript and OpenAPI; a DTO field that holds one says so
/// with `#[schema(value_type = String, ...)]` and `#[ts(type = "string")]`.
macro_rules! wire_name {
    ($(#[$meta:meta])* $name:ident, $what:literal, max = $max:literal) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
        #[serde(try_from = "String", into = "String")]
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

pub(crate) use wire_name;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ItemName;

    const WHAT: &str = "item name";

    fn name(raw: &str) -> Result<String, NameError> {
        ItemName::try_from(raw.to_owned()).map(String::from)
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
            "a\0b", "\0", "a\nb", "a\tb", "a\u{1b}b", "a\u{7f}", "a\u{85}b",
        ] {
            assert_eq!(
                name(bad),
                Err(NameError::ControlCharacter { what: WHAT }),
                "{bad:?}"
            );
        }
    }
}
