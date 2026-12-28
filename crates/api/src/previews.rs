//! What a link leads to, as the server has fetched it: a title, a description and a picture, to show in the place
//! of the bare address.
//!
//! All of it was written by strangers. It is text to show, and never HTML.

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::newtypes::{is_forbidden, is_invisible};
use crate::words::words;
use crate::{
    Day, DisplayName, FileId, LinkHref, LinkPreviewId, Timestamp, UserId, WorkspaceId,
    WorkspaceName,
};

/// Asks the server to fetch what a link leads to, for the first time or once more.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct FetchLinkPreview {
    /// It begins with `http://` or `https://`.
    #[serde(deserialize_with = "web_address")]
    pub href: LinkHref,
}

fn web_address<'de, D: Deserializer<'de>>(json: D) -> Result<LinkHref, D::Error> {
    let href = LinkHref::deserialize(json)?;
    let scheme = href.as_str().split(':').next().unwrap_or_default();
    if ["http", "https"]
        .iter()
        .any(|it| scheme.eq_ignore_ascii_case(it))
    {
        return Ok(href);
    }
    let message = "only an address that begins with http:// or https:// has a preview";
    Err(serde::de::Error::custom(message))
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
    pub href: LinkHref,
    pub state: LinkPreviewState,
    /// What was found the last time that it worked, whatever became of it since; `null` before the first.
    pub shown: Option<LinkPreviewContent>,
}

/// Plain text without control characters, all of it from the other site.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct LinkPreviewContent {
    /// At most 300 characters.
    pub title: Option<String>,
    /// At most 500 characters.
    pub description: Option<String>,
    /// What the site calls itself, or the name of its server; at most 100 characters.
    pub site: String,
    /// To download like a file of the page. It is not in the list of its files.
    pub picture: Option<FileId>,
    pub fetched_at: Timestamp,
}

impl LinkPreviewContent {
    pub const TITLE_CHARS: usize = 300;
    pub const DESCRIPTION_CHARS: usize = 500;
    pub const SITE_CHARS: usize = 100;

    /// Text of a stranger on one line, without what cannot be seen or changes how other text looks, and cut to `most`
    /// characters. `None` if nothing of it shows.
    #[must_use]
    pub fn line(raw: &str, most: usize) -> Option<String> {
        // A space keeps two words apart that a line break or something odd was between.
        let clean = |c: char| if is_forbidden(c) { ' ' } else { c };
        let text: String = raw.chars().map(clean).collect();
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.chars().all(is_invisible) {
            return None;
        }
        match text.char_indices().nth(most) {
            None => Some(text),
            Some(_) => {
                let kept: String = text.chars().take(most.saturating_sub(1)).collect();
                Some(format!("{}…", kept.trim_end()))
            }
        }
    }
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

    #[test]
    fn text_of_a_stranger_is_one_clean_line() {
        for (raw, expected) in [
            (" A\n  title\t. ", Some("A title .")),
            ("a\0b\u{202e}c\u{2028}d", Some("a b c d")),
            ("<b>x</b>", Some("<b>x</b>")),
            ("12345", Some("12345")),
            ("123456", Some("1234…")),
            ("123 56", Some("123…")),
            ("éééééé", Some("éééé…")),
            ("", None),
            (" \u{200b}\u{feff} ", None),
        ] {
            let most = if raw.chars().all(char::is_alphanumeric) || raw == "123 56" {
                5
            } else {
                300
            };
            let line = LinkPreviewContent::line(raw, most);
            assert_eq!(line.as_deref(), expected, "{raw:?}");
        }
    }
}
