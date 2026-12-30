//! Validated text. Names are one line each through `wire_name!`; `wire_text!` below is for text
//! with a rule of its own.

use ts_rs::TS as _;

use crate::newtypes::{branded, composed, is_forbidden, is_invisible, redacted_debug, wire_name};

wire_name! {
    /// What a person is called: a single line. White space around it is removed.
    DisplayName, "name", max = 100
}
wire_name! {
    /// What a workspace is called: a single line. White space around it is removed.
    WorkspaceName, "workspace name", max = 100
}
wire_name! {
    /// What a group is called: a single line. White space around it is removed.
    GroupName, "group name", max = 100
}
wire_name! {
    /// What an API token is for: a single line. White space around it is removed.
    TokenName, "token name", max = 100
}
wire_name! {
    /// What a space is called: a single line. White space around it is removed.
    SpaceName, "space name", max = 100
}
wire_name! {
    /// Why an admin took over content that nobody had full access to: a single line.
    TakeoverReason, "reason", max = 500
}
wire_name! {
    /// What people call a sign-in provider, as in "Continue with …": a single line.
    ProviderName, "provider name", max = 40
}

wire_name! {
    /// Something else that people call a page, such as "Vacation" for "Annual leave". Search treats it like the
    /// title.
    OtherName, "other name", max = 200
}

/// Why text was refused. It never repeats the text, which may be a password.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{what} must be {min} to {max} {rule}")]
pub struct TextError {
    pub(crate) what: &'static str,
    pub(crate) min: usize,
    pub(crate) max: usize,
    pub(crate) rule: &'static str,
}

/// Declares text with a rule of its own. The length limits, in characters, are written once, here,
/// for the check, the OpenAPI component, the error message and `MAX_CHARS`. `format` stands for the
/// rest of the rule in the document, and `rule` follows "must be 1 to 48" in the message.
/// `typescript` is `(type = "string")` for text people type, and a brand for text the server makes.
/// `$read` shows the text to callers: `as_str`, or `expose` where it is a secret. `Debug` is up to
/// the declaration.
macro_rules! wire_text {
    ($(#[$meta:meta])* $name:ident {
        what: $what:literal,
        rule: $rule:literal,
        format: $format:tt,
        chars: $min:tt..=$max:tt,
        normalize: $normalize:expr,
        accept: $accept:expr,
        read: $read:ident,
        typescript: ($($ts:tt)*) $(,)?
    }) => {
        $(#[$meta])*
        #[derive(
            Clone, PartialEq, Eq, Hash,
            serde::Serialize, serde::Deserialize, utoipa::ToSchema, ts_rs::TS,
        )]
        #[serde(try_from = "String", into = "String")]
        #[schema(value_type = String, min_length = $min, max_length = $max, format = $format)]
        #[ts($($ts)*)]
        pub struct $name(String);

        impl $name {
            /// Upper bound, in characters (Unicode scalar values).
            pub const MAX_CHARS: usize = $max;

            /// The validated text.
            #[must_use]
            pub fn $read(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = crate::text::TextError;

            fn try_from(raw: String) -> Result<Self, Self::Error> {
                let normalize: fn(String) -> String = $normalize;
                let accept: fn(&str) -> bool = $accept;
                let text = normalize(raw);
                if ($min..=Self::MAX_CHARS).contains(&text.chars().count()) && accept(&text) {
                    Ok(Self(text))
                } else {
                    Err(crate::text::TextError {
                        what: $what,
                        min: $min,
                        max: Self::MAX_CHARS,
                        rule: $rule,
                    })
                }
            }
        }

        impl From<$name> for String {
            fn from(text: $name) -> Self {
                text.0
            }
        }
    };
}

pub(crate) use wire_text;

wire_text! {
    /// An email address, in lower case: ASCII, one `@` with text on both sides, no spaces.
    #[derive(Debug)]
    EmailAddress {
        what: "email address",
        rule: "ASCII characters like name@example.org, without spaces",
        format: "email",
        chars: 3..=254,
        normalize: |raw| raw.to_ascii_lowercase(),
        accept: is_email,
        read: as_str,
        typescript: (type = "string"),
    }
}

wire_text! {
    /// A workspace's part of a URL: lower-case ASCII letters, digits and inner hyphens.
    #[derive(Debug)]
    WorkspaceSlug {
        what: "workspace address",
        rule: "lower-case letters, digits and hyphens, with no hyphen at either end",
        format: "slug",
        chars: 1..=48,
        normalize: |raw| raw,
        accept: is_slug,
        read: as_str,
        typescript: (as = "<Self as crate::newtypes::Branded>::Brand"),
    }
}

wire_text! {
    /// The title of a page: a single line. White space around it is removed. Empty means that the
    /// page has no title yet.
    #[derive(Debug)]
    PageTitle {
        what: "page title",
        rule: "characters on one line",
        format: "single-line",
        chars: 0..=500,
        normalize: |raw| composed(&raw),
        accept: is_single_line,
        read: as_str,
        typescript: (type = "string"),
    }
}

wire_text! {
    /// A note that tells invites apart in the admins' list, such as "Ana". May be empty. White
    /// space around it is removed.
    #[derive(Debug)]
    InviteLabel {
        what: "invite label",
        rule: "characters on one line",
        format: "single-line",
        chars: 0..=100,
        normalize: trimmed,
        accept: is_single_line,
        read: as_str,
        typescript: (type = "string"),
    }
}

wire_text! {
    /// The emoji in front of a page or a space.
    #[derive(Debug)]
    Icon {
        what: "icon",
        rule: "characters that show an emoji",
        format: "emoji",
        chars: 1..=16,
        normalize: |raw| raw,
        accept: is_icon,
        read: as_str,
        typescript: (type = "string"),
    }
}

wire_text! {
    /// The emoji to put in front of a page or a space, or `""` for none.
    #[derive(Debug)]
    IconInput {
        what: "icon",
        rule: "characters that show an emoji, or \"\" for none",
        format: "emoji",
        chars: 0..=16,
        normalize: |raw| raw,
        accept: |text| text.is_empty() || is_icon(text),
        read: as_str,
        typescript: (type = "string"),
    }
}

impl From<IconInput> for Option<Icon> {
    fn from(input: IconInput) -> Self {
        (!input.0.is_empty()).then_some(Icon(input.0))
    }
}

impl From<Option<Icon>> for IconInput {
    fn from(icon: Option<Icon>) -> Self {
        Self(icon.map(String::from).unwrap_or_default())
    }
}

wire_text! {
    /// Where something stands among its siblings: compare as text, byte by byte. The server makes
    /// every position.
    #[derive(Debug, PartialOrd, Ord)]
    Position {
        what: "position",
        rule: "ASCII letters and digits",
        format: "position",
        chars: 2..=200,
        normalize: |raw| raw,
        accept: |text| text.bytes().all(|b| b.is_ascii_alphanumeric()),
        read: as_str,
        typescript: (as = "<Self as crate::newtypes::Branded>::Brand"),
    }
}

wire_text! {
    /// A sign-in provider in an address: a lower-case ASCII letter, then letters, digits and
    /// hyphens.
    #[derive(Debug)]
    ProviderKey {
        what: "provider",
        rule: "lower-case letters, digits and hyphens, with a letter first",
        format: "provider-key",
        chars: 1..=32,
        normalize: |raw| raw,
        accept: is_provider_key,
        read: as_str,
        typescript: (type = "string"),
    }
}

wire_text! {
    /// Where a sign-in through a provider leads: `/`, or a path under `/w/`, `/account/` or
    /// `/admin/`, written the way a browser sends it. Without `//`, a backslash or a dot segment,
    /// so no browser can read it as an address elsewhere.
    #[derive(Debug)]
    ReturnPath {
        what: "return address",
        rule: "characters: a path of this app such as /w/family, without // or ..",
        format: "return-path",
        chars: 1..=500,
        normalize: |raw| raw,
        accept: is_return_path,
        read: as_str,
        typescript: (type = "string"),
    }
}

wire_text! {
    /// A password somebody chose, taken exactly as typed.
    NewPassword {
        what: "password",
        rule: "characters long",
        format: "password",
        chars: 10..=200,
        normalize: |raw| raw,
        accept: |_| true,
        read: expose,
        typescript: (type = "string"),
    }
}
redacted_debug!(NewPassword);

wire_text! {
    /// What somebody typed as their current password. Only its length is checked, so that signing
    /// in does not explain the rules for passwords.
    PasswordInput {
        what: "password",
        rule: "characters long",
        format: "password",
        chars: 0..=1000,
        normalize: |raw| raw,
        accept: |_| true,
        read: expose,
        typescript: (type = "string"),
    }
}
redacted_debug!(PasswordInput);

branded!(WorkspaceSlug);
branded!(Position);

fn trimmed(raw: String) -> String {
    raw.trim().to_owned()
}

pub(crate) fn is_single_line(text: &str) -> bool {
    !text.chars().any(is_forbidden)
}

/// The format of text that is one line and may be empty: a title, a label.
pub const SINGLE_LINE: &str = "single-line";

/// What text of the format [`SINGLE_LINE`] may hold, as a `pattern` for the API document: any
/// characters but the forbidden ones. A browser reads it to put right what somebody types or
/// pastes, instead of sending what would be refused. A test holds it to the check here for every
/// character there is. It is slightly stricter than the server, which trims before it checks.
pub const SINGLE_LINE_PATTERN: &str = r"^[^\u0000-\u001F\u007F-\u009F\u2028-\u202E\u2066-\u2069]*$";

/// Deliberately simple: whether an address works only shows when mail to it arrives.
fn is_email(text: &str) -> bool {
    let sides = text.split_once('@');
    text.bytes().all(|b| b.is_ascii_graphic())
        && sides
            .is_some_and(|(name, host)| !name.is_empty() && !host.is_empty() && !host.contains('@'))
}

fn is_slug(text: &str) -> bool {
    text.bytes()
        .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'))
        && !text.starts_with('-')
        && !text.ends_with('-')
}

fn is_provider_key(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_lowercase())
        && text
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'))
}

fn is_return_path(text: &str) -> bool {
    let is_known = text == "/"
        || ["/w/", "/account/", "/admin/"]
            .iter()
            .any(|start| text.starts_with(start));
    is_known
        && text.bytes().all(|b| b.is_ascii_graphic() && b != b'\\')
        && !text.contains("//")
        && !text.split(['/', '?', '#']).any(is_dot_segment)
}

/// Browsers walk up at these, also when the dots are escaped.
fn is_dot_segment(segment: &str) -> bool {
    let segment = segment.to_ascii_lowercase().replace("%2e", ".");
    matches!(segment.as_str(), "." | "..")
}

/// No white space, and something to see that is not plain ASCII text.
fn is_icon(text: &str) -> bool {
    is_single_line(text)
        && !text.chars().any(char::is_whitespace)
        && text.chars().any(|c| !c.is_ascii() && !is_invisible(c))
}

/// The name without every `'s` that ends a word.
fn without_possessives(name: &str) -> String {
    let mut parts = name.split(['\'', '’']);
    let mut kept = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        match part.strip_prefix('s') {
            Some(rest) if !rest.starts_with(|c: char| c.is_ascii_alphanumeric()) => {
                kept.push_str(rest);
            }
            Some(_) | None => {
                kept.push('\'');
                kept.push_str(part);
            }
        }
    }
    kept
}

impl PageTitle {
    /// The title that comes closest to `raw`, which may be from another program: what no title can have is a
    /// space, and what is too long is cut.
    #[must_use]
    pub fn nearest(raw: &str) -> Self {
        let line = raw.replace(is_forbidden, " ");
        let cut: String = composed(&line).chars().take(Self::MAX_CHARS).collect();
        // The cut may be in front of a space.
        Self(cut.trim_end().to_owned())
    }

    /// This title with `suffix` after it, cut so that the two fit.
    #[must_use]
    pub fn with_suffix(&self, suffix: &str) -> Self {
        let room = Self::MAX_CHARS.saturating_sub(suffix.chars().count());
        let kept: String = self.0.chars().take(room).collect();
        Self::nearest(&format!("{}{suffix}", kept.trim_end()))
    }
}

impl WorkspaceSlug {
    /// An address made from a name: every run of other characters becomes one hyphen. A name
    /// without an ASCII letter or digit gives `workspace`. Of "Ana's workspace" the `'s` is left out.
    #[must_use]
    pub fn from_name(name: &str) -> Self {
        let mut slug = String::new();
        for word in without_possessives(name)
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|word| !word.is_empty())
        {
            if !slug.is_empty() {
                slug.push('-');
            }
            slug.push_str(&word.to_ascii_lowercase());
        }
        // ASCII only, so this is a character boundary.
        slug.truncate(Self::MAX_CHARS);
        let slug = slug.trim_end_matches('-');
        Self(if slug.is_empty() { "workspace" } else { slug }.to_owned())
    }
}

/// Every text type, whether or not a DTO holds one yet.
pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    DisplayName::export_all(config)?;
    WorkspaceName::export_all(config)?;
    GroupName::export_all(config)?;
    TokenName::export_all(config)?;
    SpaceName::export_all(config)?;
    TakeoverReason::export_all(config)?;
    ProviderName::export_all(config)?;
    ProviderKey::export_all(config)?;
    ReturnPath::export_all(config)?;
    EmailAddress::export_all(config)?;
    WorkspaceSlug::export_all(config)?;
    PageTitle::export_all(config)?;
    OtherName::export_all(config)?;
    InviteLabel::export_all(config)?;
    Icon::export_all(config)?;
    IconInput::export_all(config)?;
    Position::export_all(config)?;
    NewPassword::export_all(config)?;
    PasswordInput::export_all(config)
}

#[cfg(test)]
#[path = "text_tests.rs"]
mod tests;
