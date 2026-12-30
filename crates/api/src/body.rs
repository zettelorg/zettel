//! What is on a page, as programs read and write it.

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{Block, BodyPoint, MarkdownLoss, PageId, PageNode, Timestamp};

/// Reads a value that may be left out, for a type that has a default. Many programs send whatever they leave out as
/// `null`, so that says the same as nothing. An `Option` reads it so by itself.
pub(crate) fn left_out<'de, D, T>(json: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Option::deserialize(json).map(Option::unwrap_or_default)
}

/// Reads a value that may be `null` and may not be left out. Everywhere else the two mean the same. Here
/// `null` gives up what is on a page, so somebody has to have said it: a person or a program that forgets
/// the version must not overwrite anything.
pub(crate) fn decided<'de, D, T>(json: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(json)
}

crate::newtypes::wire_bytes! {
    /// Which content of which page somebody has read. The page is a part of it: two pages that were written
    /// equally often have the same [`BodyPoint`], and what was read of one must not replace what is on the
    /// other.
    PageVersion {
        bytes: 24,
        digits: 48,
        pattern: "^[0-9a-f]{48}$",
        what: "a version of a page",
    }
}

impl PageVersion {
    /// The version of a page whose content is this point of its document.
    #[must_use]
    pub fn of(page: PageId, point: BodyPoint) -> Self {
        let (generation, seq, writer) = point.parts();
        let writer = writer.as_u128().wrapping_add(page.0.as_u128());
        Self(*BodyPoint::new(generation, seq, Uuid::from_u128(writer)).as_bytes())
    }

    /// The point of this page that somebody means with it. If it is the version of another page, that is none
    /// that this page can have.
    #[must_use]
    pub fn on(self, page: PageId) -> BodyPoint {
        let (generation, seq, writer) = BodyPoint::from(self.0).parts();
        let writer = writer.as_u128().wrapping_sub(page.0.as_u128());
        BodyPoint::new(generation, seq, Uuid::from_u128(writer))
    }
}

/// The content of a page at one moment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PageBody {
    pub version: PageVersion,
    /// From top to bottom. What is inside a block comes right after it, with a larger `indent`.
    pub blocks: Vec<Block>,
}

crate::newtypes::wire_bytes! {
    /// Which Markdown of a page somebody has read: the version of the page, and which titles of pages
    /// and names of people stood in it. Those belong to the text too: written back after such a title has
    /// changed, the old one would be taken for words of the author.
    MarkdownVersion {
        bytes: 32,
        digits: 64,
        pattern: "^[0-9a-f]{64}$",
        what: "a version of the Markdown of a page",
    }
}

impl MarkdownVersion {
    /// `names` is the fingerprint of the names in the text.
    #[must_use]
    pub fn new(body: PageVersion, names: [u8; 8]) -> Self {
        let mut bytes = [0; Self::BYTES];
        bytes[..PageVersion::BYTES].copy_from_slice(body.as_bytes());
        bytes[PageVersion::BYTES..].copy_from_slice(&names);
        Self(bytes)
    }

    /// For somebody who does not know all that is on the page, or has not said which version they know. Pieces of it can be exchanged, since whoever
    /// names a piece has read it, but no names are those of this version, so it is never replaced as a whole.
    #[must_use]
    pub fn unread(body: PageVersion) -> Self {
        Self::new(body, [0; 8])
    }

    /// The version of the page.
    #[must_use]
    pub fn body(self) -> PageVersion {
        let [body @ .., _, _, _, _, _, _, _, _] = self.0;
        body.into()
    }

    /// The fingerprint of the names.
    #[must_use]
    pub fn names(self) -> [u8; 8] {
        let [.., a, b, c, d, e, f, g, h] = self.0;
        [a, b, c, d, e, f, g, h]
    }
}

/// The content of a page as Markdown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct MarkdownBody {
    pub version: MarkdownVersion,
    pub markdown: String,
    /// What this page has and Markdown cannot say. It stays on every block that is not changed.
    pub loses: Vec<MarkdownLoss>,
}

/// The newest content of a damaged page that can still be read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct LastGoodBody {
    pub version: PageVersion,
    pub at: Timestamp,
    pub blocks: Vec<Block>,
}

/// What a damaged page starts again with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct RecoverBody {
    /// The version that was offered, or `null` to start with an empty page, which has to be said.
    #[serde(deserialize_with = "decided")]
    #[schema(required = true)]
    pub from: Option<PageVersion>,
}

/// A damaged page that has begun again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct RecoveredBody {
    /// The version that it began again with.
    pub version: PageVersion,
}

/// One part of a list of pages, by id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PageList {
    pub pages: Vec<PageNode>,
    /// The last id of this part, to ask for the next one with; `null` on the last part.
    pub next: Option<PageId>,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    PageBody::export_all(config)?;
    MarkdownBody::export_all(config)?;
    LastGoodBody::export_all(config)?;
    RecoverBody::export_all(config)?;
    RecoveredBody::export_all(config)?;
    PageList::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn version() -> MarkdownVersion {
        let point = BodyPoint::new(1, 42, Uuid::from_u128(7));
        let body = PageVersion::of(PageId(Uuid::from_u128(9)), point);
        MarkdownVersion::new(body, [1, 2, 3, 4, 5, 6, 7, 8])
    }

    /// Two notes that a script has made with one request each were written equally often, by the same server.
    #[test]
    fn a_version_belongs_to_one_page() {
        let (shopping, contract) = (PageId(Uuid::now_v7()), PageId(Uuid::now_v7()));
        let writers = [Uuid::now_v7(), Uuid::max(), Uuid::nil(), shopping.0];
        for writer in writers {
            let point = BodyPoint::new(1, 1, writer);
            let version = PageVersion::of(shopping, point);
            assert_eq!(version.on(shopping), point);
            assert_ne!(version.on(contract), point);
            assert_ne!(version, PageVersion::of(contract, point));
        }
        // What has not been read does for no page.
        let unread = PageVersion::of(shopping, BodyPoint::new(1, 1, writers[0]).unread());
        assert_ne!(unread.on(contract), BodyPoint::new(1, 1, writers[0]));
        assert_ne!(unread.on(shopping), BodyPoint::new(1, 1, writers[0]));
    }

    #[test]
    fn a_version_of_markdown_holds_the_one_of_the_page_and_the_names() {
        let page = PageId(Uuid::from_u128(9));
        let point = BodyPoint::new(1, 42, Uuid::from_u128(7));
        assert_eq!(version().body().on(page), point);
        assert_eq!(version().names(), [1, 2, 3, 4, 5, 6, 7, 8]);
        let text = String::from(version());
        assert_eq!(text.len(), 64);
        assert!(text.starts_with(&String::from(version().body())), "{text}");
        assert_eq!(MarkdownVersion::try_from(text.clone()), Ok(version()));
        for bad in [&text[..48], &text.to_uppercase(), &format!("{text}00")] {
            assert!(MarkdownVersion::try_from(bad.to_owned()).is_err(), "{bad}");
        }
    }

    /// Whoever leaves it out may not know that they give up what is on the page.
    #[test]
    fn a_page_starts_again_empty_only_for_somebody_who_says_so() {
        let empty = json!({ "from": null });
        assert!(serde_json::from_value::<RecoverBody>(empty).is_ok());
        let refused = serde_json::from_value::<RecoverBody>(json!({})).unwrap_err();
        assert!(refused.to_string().contains("from"), "{refused}");
        // A program knows only the document.
        let schema =
            serde_json::to_value(<RecoverBody as utoipa::PartialSchema>::schema()).unwrap();
        assert_eq!(schema["required"], json!(["from"]));
    }
}
