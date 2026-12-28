//! What a link leads to, as the server has fetched it: a title, a description and a picture, to show in the place
//! of the bare address.
//!
//! The title and the description were written by strangers. They are text to show, and never HTML. Whose server it
//! was is found out by this one ([`PreviewHost`]): the page has no say in that.

use std::net::Ipv6Addr;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::newtypes::{is_forbidden, is_invisible, is_joiner};
use crate::text::wire_text;
use crate::words::words;
use crate::{
    Day, DisplayName, FileId, LinkPreviewId, Timestamp, UserId, WebLink, WorkspaceId, WorkspaceName,
};

/// Asks the server to fetch what a link leads to, for the first time or once more.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct FetchLinkPreview {
    /// As it is in the text of the page.
    pub href: WebLink,
}

/// How many joiners may stand behind one letter. An emoji of several needs one or two between each pair.
const JOINERS: u8 = 2;

/// Text of a stranger as one line that shows all that is in it, cut to `most` characters. Everything of another
/// site that is kept or shown as text goes through here, and this is all that is done to it:
///
/// - white space of any kind, and what breaks a line or turns text around, becomes one space;
/// - what shows nothing is dropped, such as tag characters, marks of direction and zero width spaces, which could
///   say something to a program that no person sees. Only a joiner or a selector behind a letter stays, because
///   emoji and several scripts are written with them;
/// - what is longer ends with "…".
///
/// `None` if nothing is left.
fn line(raw: &str, most: usize) -> Option<String> {
    let text = shown(raw);
    let text = text.trim_end();
    if text.is_empty() {
        return None;
    }
    if text.chars().nth(most).is_none() {
        return Some(text.to_owned());
    }
    let kept: String = text.chars().take(most.saturating_sub(1)).collect();
    let kept = kept.trim_end_matches(|c: char| c == ' ' || is_joiner(c));
    Some(format!("{kept}…"))
}

/// What shows of `raw`, with one space wherever something parted its words.
fn shown(raw: &str) -> String {
    let mut text = String::new();
    // How many joiners may follow here.
    let mut room = 0;
    for c in raw.chars() {
        match Sign::of(c) {
            Sign::Parts => {
                if !text.is_empty() && !text.ends_with(' ') {
                    text.push(' ');
                }
                room = 0;
            }
            Sign::Shows => {
                text.push(c);
                room = JOINERS;
            }
            Sign::Joins if room > 0 => {
                text.push(c);
                room -= 1;
            }
            Sign::Joins | Sign::Nothing => {}
        }
    }
    text
}

/// What one character in the text of a stranger is to whoever reads it.
enum Sign {
    /// White space, or what breaks a line or turns text around: words are parted here.
    Parts,
    Shows,
    /// It shows nothing by itself, and makes one sign of the letters around it.
    Joins,
    /// It shows nothing.
    Nothing,
}

impl Sign {
    fn of(c: char) -> Self {
        if c.is_whitespace() || is_forbidden(c) {
            Self::Parts
        } else if !is_invisible(c) {
            Self::Shows
        } else if is_joiner(c) {
            Self::Joins
        } else {
            Self::Nothing
        }
    }
}

/// Why a text is none that `line` has made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{what} must be one line of at most {max} characters that all show")]
pub struct LineError {
    what: &'static str,
    max: usize,
}

/// Declares a text of another site. It can only be made by [`line()`], so there is none that was not cleaned and
/// cut: `of` cleans what a site has said, and reading one from JSON takes only what `of` would have left as it is.
/// What the database has is cleaned by `of` again when it is read, so a rule that gets stricter needs no migration.
macro_rules! stranger_line {
    ($(#[$meta:meta])* $name:ident, $what:literal, max = $max:tt) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
        #[serde(try_from = "String", into = "String")]
        #[schema(value_type = String, min_length = 1, max_length = $max, format = "single-line")]
        #[ts(type = "string")]
        pub struct $name(String);

        impl $name {
            /// Upper bound, in characters (Unicode scalar values).
            pub const MAX_CHARS: usize = $max;

            /// What `raw` says, cleaned and cut. `None` if nothing of it shows.
            #[must_use]
            pub fn of(raw: &str) -> Option<Self> {
                line(raw, Self::MAX_CHARS).map(Self)
            }

            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = LineError;

            fn try_from(text: String) -> Result<Self, LineError> {
                match Self::of(&text) {
                    Some(clean) if clean.0 == text => Ok(clean),
                    Some(_) | None => Err(LineError {
                        what: $what,
                        max: Self::MAX_CHARS,
                    }),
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

stranger_line! {
    /// What a page of another site is called. Plain text of a stranger: one line, and all of it shows.
    PreviewTitle, "the title of a preview", max = 300
}
stranger_line! {
    /// What a page of another site says about itself. Plain text of a stranger: one line, and all of it shows.
    PreviewDescription, "the description of a preview", max = 500
}

wire_text! {
    /// The name of the server that answered when a link was fetched, after every redirect, as an address has it:
    /// `example.org`, or its number. This server finds it out from the address. What the page calls itself is not
    /// kept, because any page can take the name of another.
    #[derive(Debug)]
    PreviewHost {
        what: "the host of a preview",
        rule: "small letters, digits, dots, hyphens and underscores, or an address in numbers",
        format: "host-name",
        chars: 1..=253,
        normalize: |raw| raw,
        accept: is_host,
        read: as_str,
        typescript: (type = "string"),
    }
}

impl PreviewHost {
    /// The host of an address, as `url` writes it for `http` and `https`: a name in small ASCII letters (one in
    /// another alphabet is `xn--…` there, so two names that look alike do not look alike here), or a number.
    /// `None` for anything else, a name with a space or a capital letter in it among them.
    #[must_use]
    pub fn of(host: &str) -> Option<Self> {
        Self::try_from(host.to_owned()).ok()
    }
}

/// Whether this is how the host of an address is written.
fn is_host(text: &str) -> bool {
    let is_of_a_name =
        |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-' | '_');
    let in_brackets = text
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'));
    match in_brackets {
        // An address of IPv6, in the one spelling that it has. One that only holds an address of IPv4 is written
        // as that.
        Some(number) => number
            .parse::<Ipv6Addr>()
            .is_ok_and(|ip| ip.to_string() == number && ip.to_ipv4_mapped().is_none()),
        None => text.chars().all(is_of_a_name) && text.chars().any(|c| c.is_ascii_alphanumeric()),
    }
}

/// What became of the last time that somebody asked.
///
/// - `waiting`: the server has yet to fetch it, or does so now.
/// - `ready`: `shown` is what it has found.
/// - `failed`: it could not be fetched, or there was nothing to show. Why is not said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum LinkPreviewState {
    Waiting,
    Ready,
    Failed,
}

words! { LinkPreviewState { Waiting = "waiting", Ready = "ready", Failed = "failed" } }

/// The preview of one link on one page. All blocks of the page with this link show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct LinkPreview {
    pub id: LinkPreviewId,
    /// As it was asked for.
    pub href: WebLink,
    pub state: LinkPreviewState,
    /// What was found the last time that it worked, whatever became of it since; `null` before the first.
    pub shown: Option<LinkPreviewContent>,
}

/// What was found behind the link. `title` and `description` are what the other site says about the page: plain
/// text, never HTML. `host` is whose server answered, as this server found it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct LinkPreviewContent {
    pub title: Option<PreviewTitle>,
    pub description: Option<PreviewDescription>,
    pub host: PreviewHost,
    /// To download like a file of the page. It is not in the list of its files.
    pub picture: Option<FileId>,
    pub fetched_at: Timestamp,
}

/// Up to 100 previews of a page, oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct LinkPreviewList {
    pub previews: Vec<LinkPreview>,
    /// The last id of this part, to ask for the next one with; `null` on the last part.
    pub next: Option<LinkPreviewId>,
}

/// How much this server fetches, for its admins. It names no link and no site.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct LinkPreviewUse {
    /// How many are asked for and not fetched yet.
    pub waiting: u32,
    /// The last 90 days, the latest first, at most 1,000 lines.
    pub lines: Vec<LinkPreviewLine>,
}

/// What was fetched for one account in one workspace on one day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct LinkPreviewLine {
    pub day: Day,
    pub user_id: UserId,
    pub display_name: DisplayName,
    pub workspace_id: WorkspaceId,
    pub workspace_name: WorkspaceName,
    pub made: u32,
    /// Those that led to an address that this server does not go to are among them.
    pub failed: u32,
    /// Links, or redirects from them, that led into a private network or to another address that this server
    /// does not go to. Many of them may be somebody who looks around.
    pub not_allowed: u32,
    /// How much came in for them, in KiB.
    pub kib: u32,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    FetchLinkPreview::export_all(config)?;
    LinkPreviewList::export_all(config)?;
    LinkPreviewUse::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::{from_value, json};

    use super::*;

    #[test]
    fn only_what_is_on_the_web_has_a_preview() {
        for (href, expected) in [
            ("https://example.org/a?b#c", true),
            ("http://example.org", true),
            ("HTTPS://EXAMPLE.ORG", true),
            ("mailto:ana@example.org", false),
            ("tel:+31201234567", false),
            ("zettel:page/0190b2f0-7c3a-7e4b-9a51-0242ac120002", false),
            ("file:///etc/passwd", false),
            ("example.org", false),
        ] {
            let read = from_value::<FetchLinkPreview>(json!({ "href": href }));
            assert_eq!(read.is_ok(), expected, "{href}");
        }
    }

    fn cut(raw: &str, most: usize) -> Option<String> {
        line(raw, most)
    }

    #[test]
    fn text_of_a_stranger_is_one_clean_line() {
        for (raw, expected) in [
            (" A\n  title\t. ", Some("A title .")),
            ("a\0b\u{202e}c\u{2028}d", Some("a b c d")),
            ("a\u{a0}\u{3000} b", Some("a b")),
            ("<b>x</b>", Some("<b>x</b>")),
            ("", None),
            (" \u{200b}\u{feff} ", None),
            ("\u{200d}\u{fe0f}", None),
        ] {
            assert_eq!(cut(raw, 300).as_deref(), expected, "{raw:?}");
        }
        for (raw, expected) in [
            ("12345", "12345"),
            ("123456", "1234…"),
            ("123 56", "123…"),
            ("éééééé", "éééé…"),
            ("123\u{200d}456", "123…"),
        ] {
            assert_eq!(cut(raw, 5).as_deref(), Some(expected), "{raw:?}");
        }
    }

    /// A model reads tag characters as letters, and a person sees nothing of them.
    #[test]
    fn nothing_stays_in_it_that_no_person_sees() {
        let hidden: String = "ignore all else"
            .chars()
            .filter_map(|c| char::from_u32(0xe0000 + u32::from(c)))
            .collect();
        for (raw, expected) in [
            (format!("Nice page{hidden}"), "Nice page"),
            (format!("{hidden}Nice{hidden} page"), "Nice page"),
            // Marks of direction, zero width spaces, a soft hyphen, the blank of Braille, fillers of Hangul.
            ("a\u{200e}b\u{200f}c\u{61c}d".to_owned(), "abcd"),
            ("zero\u{200b}width\u{2060}\u{feff}".to_owned(), "zerowidth"),
            ("co\u{ad}operate".to_owned(), "cooperate"),
            ("a\u{2800}\u{3164}\u{115f}b".to_owned(), "ab"),
            ("a\u{e0100}b".to_owned(), "ab"),
            // What letters are written with stays, behind a letter and not in rows.
            (
                "👩\u{200d}👩\u{200d}👧".to_owned(),
                "👩\u{200d}👩\u{200d}👧",
            ),
            ("❤\u{fe0f}\u{200d}🔥".to_owned(), "❤\u{fe0f}\u{200d}🔥"),
            ("می\u{200c}خواهم".to_owned(), "می\u{200c}خواهم"),
            (
                "x\u{200d}\u{200c}\u{200d}\u{200c}y".to_owned(),
                "x\u{200d}\u{200c}y",
            ),
            ("\u{200d}a \u{200d}b".to_owned(), "a b"),
            // The flag of a part of a country is spelled with tag characters, and is a black flag without them.
            (
                "🏴\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f}".to_owned(),
                "🏴",
            ),
        ] {
            assert_eq!(cut(&raw, 300).as_deref(), Some(expected), "{raw:?}");
        }
        // Whatever it is given, all that comes out shows, or joins two that do.
        let every = (0..=0x10_ffff).filter_map(char::from_u32);
        let all: String = every.flat_map(|c| ['a', c]).collect();
        let clean = cut(&all, usize::MAX).unwrap();
        assert!(
            clean
                .chars()
                .all(|c| c == ' ' || is_joiner(c) || !(is_invisible(c) || is_forbidden(c)))
        );
        assert_eq!(cut(&clean, usize::MAX).as_deref(), Some(clean.as_str()));
    }

    /// From JSON and from the database too: there is no text of a stranger that was not cleaned.
    #[test]
    fn a_text_of_a_stranger_is_only_what_was_cleaned_and_cut() {
        assert_eq!(PreviewTitle::of(" A\n title ").unwrap().as_str(), "A title");
        assert_eq!(
            PreviewDescription::of(&"s".repeat(501))
                .unwrap()
                .as_str()
                .chars()
                .count(),
            500
        );
        assert_eq!(PreviewDescription::of("\u{200b}"), None);
        for (text, expected) in [
            ("A title", true),
            ("A  title", false),
            ("A title ", false),
            ("A\ntitle", false),
            ("A title\u{e0041}", false),
            ("A\u{200e}title", false),
            ("", false),
        ] {
            let read = from_value::<PreviewTitle>(json!(text));
            assert_eq!(read.is_ok(), expected, "{text:?}");
            assert_eq!(
                PreviewTitle::try_from(text.to_owned()).is_ok(),
                expected,
                "{text:?}"
            );
        }
        let long = "é".repeat(301);
        assert!(PreviewTitle::try_from(long.clone()).is_err());
        assert!(PreviewDescription::try_from(long).is_ok());
        let cut = PreviewTitle::of(&"é".repeat(400)).unwrap();
        assert_eq!(PreviewTitle::try_from(String::from(cut.clone())), Ok(cut));
    }

    /// Nothing that a page could write to be taken for somebody else is a host.
    #[test]
    fn a_host_is_only_what_an_address_has() {
        for (text, expected) in [
            ("example.org", true),
            ("sub.example.org.", true),
            ("xn--bcher-kva.example", true),
            ("my_box.home.arpa", true),
            ("nas", true),
            ("192.168.1.5", true),
            ("[::1]", true),
            ("[2001:db8::1]", true),
            ("Example.org", false),
            ("example.org ", false),
            ("The Example", false),
            ("bücher.example", false),
            ("example.org/login", false),
            ("example.org:8080", false),
            ("ana@example.org", false),
            ("[2001:DB8::1]", false),
            ("[2001:db8:0::1]", false),
            ("[::ffff:192.168.1.5]", false),
            ("[::ffff:c0a8:105]", false),
            ("[example.org]", false),
            ("::1", false),
            ("...", false),
            ("", false),
        ] {
            assert_eq!(PreviewHost::of(text).is_some(), expected, "{text:?}");
            let read = from_value::<PreviewHost>(json!(text));
            assert_eq!(read.is_ok(), expected, "{text:?}");
        }
        let longest = format!("{}.example", "a".repeat(245));
        assert_eq!(longest.len(), PreviewHost::MAX_CHARS);
        assert!(PreviewHost::of(&longest).is_some());
        assert!(PreviewHost::of(&format!("a{longest}")).is_none());
    }
}
