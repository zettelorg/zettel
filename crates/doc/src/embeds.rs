//! What a page can show of other sites inside of itself, in a frame: videos, maps and the like.
//!
//! The one list of them is [`EmbedKind`]. A new one is a variant, the origin of its frame, and how its links are read.
//! The server allows frames of exactly these origins, and the editor has the same rules in its own terms: a test there
//! compares them with [`embed_cases()`].
//!
//! Only the link is ever stored. The address of the frame is made here from parts that have been looked at one by one,
//! never by passing on what somebody has written.

use serde::Serialize;
use url::Url;
use zettel_api::LinkHref;

mod links;

use links::{figma, loom, openstreetmap, spotify, vimeo, youtube};

/// A site that a page can show something of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EmbedKind {
    Youtube,
    Vimeo,
    Openstreetmap,
    Figma,
    Loom,
    Spotify,
}

/// What the site gets to know of the page that the frame is on, beside that somebody has opened it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Referrer {
    Nothing,
    /// The address of this server, and not that of the page.
    Server,
}

impl EmbedKind {
    pub const ALL: [Self; 6] = [
        Self::Youtube,
        Self::Vimeo,
        Self::Openstreetmap,
        Self::Figma,
        Self::Loom,
        Self::Spotify,
    ];

    /// What people call it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Youtube => "YouTube",
            Self::Vimeo => "Vimeo",
            Self::Openstreetmap => "OpenStreetMap",
            Self::Figma => "Figma",
            Self::Loom => "Loom",
            Self::Spotify => "Spotify",
        }
    }

    /// Where its frames come from. Nothing else of the internet may be in a frame.
    #[must_use]
    pub const fn origin(self) -> &'static str {
        match self {
            // Sets no cookie before somebody presses play.
            Self::Youtube => "https://www.youtube-nocookie.com",
            Self::Vimeo => "https://player.vimeo.com",
            Self::Openstreetmap => "https://www.openstreetmap.org",
            Self::Figma => "https://embed.figma.com",
            Self::Loom => "https://www.loom.com",
            Self::Spotify => "https://open.spotify.com",
        }
    }

    /// YouTube plays nothing for a page that does not say where it is ("Error 153").
    #[must_use]
    pub const fn referrer(self) -> Referrer {
        match self {
            Self::Youtube => Referrer::Server,
            Self::Vimeo | Self::Openstreetmap | Self::Figma | Self::Loom | Self::Spotify => {
                Referrer::Nothing
            }
        }
    }

    /// What comes after the origin, for a link that leads to something of this site.
    fn path(self, link: &Url) -> Option<String> {
        match self {
            Self::Youtube => youtube(link),
            Self::Vimeo => vimeo(link),
            Self::Openstreetmap => openstreetmap(link),
            Self::Figma => figma(link),
            Self::Loom => loom(link),
            Self::Spotify => spotify(link),
        }
    }
}

/// What to put into the frame for a link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Embed {
    pub kind: EmbedKind,
    pub frame: String,
}

/// `None` for a link that no kind knows, which is shown as a link.
#[must_use]
pub fn embed_of(href: &LinkHref) -> Option<Embed> {
    let link = Url::parse(href.as_str()).ok()?;
    let is_plain = matches!(link.scheme(), "http" | "https")
        && link.port().is_none()
        && link.username().is_empty()
        && link.password().is_none();
    if !is_plain {
        return None;
    }
    let mut kinds = EmbedKind::ALL.into_iter();
    kinds.find_map(|kind| {
        let frame = format!("{}{}", kind.origin(), kind.path(&link)?);
        Some(Embed { kind, frame })
    })
}

/// A kind as the editor needs to know it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct EmbedSite {
    pub kind: EmbedKind,
    pub name: &'static str,
    pub origin: &'static str,
    pub referrer: Referrer,
}

/// A link, and what is shown for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EmbedCase {
    pub href: &'static str,
    pub embed: Option<Embed>,
}

/// All kinds, and the rules in examples.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EmbedCases {
    pub sites: Vec<EmbedSite>,
    pub cases: Vec<EmbedCase>,
}

/// What the editor compares its own rules with.
#[must_use]
pub fn embed_cases() -> EmbedCases {
    let sites = EmbedKind::ALL.iter().map(|kind| EmbedSite {
        kind: *kind,
        name: kind.name(),
        origin: kind.origin(),
        referrer: kind.referrer(),
    });
    let cases = links::EXAMPLES.iter().map(|href| EmbedCase {
        href,
        embed: LinkHref::parse(href).ok().and_then(|href| embed_of(&href)),
    });
    EmbedCases {
        sites: sites.collect(),
        cases: cases.collect(),
    }
}

#[cfg(test)]
#[path = "embeds_tests.rs"]
mod tests;
