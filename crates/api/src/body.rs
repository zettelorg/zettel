//! What is on a page, as programs read and write it.

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::blocks::small_number;
use crate::parts::wire_list;
use crate::{
    Block, BodyPoint, Icon, LiveOrTrashed, MarkdownLoss, PageId, PageNode, PageTitle, PathStep,
    SpaceId, SubpageCount, TagName, Timestamp,
};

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
    /// Which Markdown of a page somebody has read: the version of the page, which titles of pages
    /// and names of people stood in it, and how much of it that was. The names belong to the text too: written
    /// back after such a title has changed, the old one would be taken for words of the author.
    MarkdownVersion {
        bytes: 32,
        digits: 64,
        pattern: "^[0-9a-f]{64}$",
        what: "a version of the Markdown of a page",
    }
}

/// What somebody was given when they got a [`MarkdownVersion`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MarkdownExtent {
    /// The whole text of the page.
    Page,
    /// Less than that: a part of the text of the page, or nothing.
    PartOfPage,
    /// What stands under one heading, or a part of it. Its parts are counted by themselves, so the next part of it is
    /// not the next part of the page.
    Section,
}

impl MarkdownVersion {
    /// In the last byte: whoever has this version was given the whole text.
    const WHOLE: u8 = 1;
    /// In the last byte, and only without the other: they asked for what stands under a heading.
    const SECTION: u8 = 2;

    /// For somebody who was given the whole text. `names` is the fingerprint of the names in it.
    #[must_use]
    pub fn new(body: PageVersion, names: [u8; 8]) -> Self {
        Self::given(MarkdownExtent::Page, body, names)
    }

    /// For somebody who was given this much of the text.
    #[must_use]
    pub fn given(extent: MarkdownExtent, body: PageVersion, names: [u8; 8]) -> Self {
        let Self(mut bytes) = Self::part(body, names);
        bytes[Self::BYTES - 1] |= match extent {
            MarkdownExtent::Page => Self::WHOLE,
            MarkdownExtent::PartOfPage => 0,
            MarkdownExtent::Section => Self::SECTION,
        };
        Self(bytes)
    }

    /// For somebody who was given a part of the text. All parts of one text have the same version, and those of
    /// another one, also if only a name in it is another, have another. Pieces of the text can be exchanged with it,
    /// since whoever names a piece has read it, and the page is never replaced as a whole.
    #[must_use]
    pub fn part(body: PageVersion, names: [u8; 8]) -> Self {
        let mut bytes = [0; Self::BYTES];
        bytes[..PageVersion::BYTES].copy_from_slice(body.as_bytes());
        bytes[PageVersion::BYTES..].copy_from_slice(&names);
        bytes[Self::BYTES - 1] &= !(Self::WHOLE | Self::SECTION);
        Self(bytes)
    }

    /// The same for somebody who was given nothing of it, or has not said which version they know: they may not know
    /// what else is on the page.
    #[must_use]
    pub fn unread(body: PageVersion) -> Self {
        Self::part(body, [0; 8])
    }

    /// Whether both are of the same text, with the same names in it, however much of it was read.
    #[must_use]
    pub fn is_of_the_text_of(self, other: Self) -> bool {
        let text = |of: Self| Self::part(of.body(), of.names());
        text(self) == text(other)
    }

    /// The version of the page.
    #[must_use]
    pub fn body(self) -> PageVersion {
        let [body @ .., _, _, _, _, _, _, _, _] = self.0;
        body.into()
    }

    /// The fingerprint of the names, with the bits that say how much was read in it.
    fn names(self) -> [u8; 8] {
        let mut names = [0; 8];
        names.copy_from_slice(&self.0[PageVersion::BYTES..]);
        names
    }

    /// What whoever has it was given.
    #[must_use]
    pub fn extent(self) -> MarkdownExtent {
        let last = self.0[Self::BYTES - 1];
        if last & Self::WHOLE == Self::WHOLE {
            MarkdownExtent::Page
        } else if last & Self::SECTION == Self::SECTION {
            MarkdownExtent::Section
        } else {
            MarkdownExtent::PartOfPage
        }
    }

    /// Whether it is of the whole text.
    #[must_use]
    pub fn is_whole(self) -> bool {
        self.extent() == MarkdownExtent::Page
    }

    /// Whether whoever has it was given the whole text with just these names in it.
    #[must_use]
    pub fn knows(self, names: [u8; 8]) -> bool {
        self.is_whole() && self.is_of_the_text_of(Self::new(self.body(), names))
    }
}

small_number! {
    /// Which part of a long text it is, or how many parts there are.
    PartNumber(u16, "u16"), "the number of a part", 1..=9999
}

/// A page directly below another one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Subpage {
    pub id: PageId,
    pub title: PageTitle,
}

/// The pages directly below one, as far as its reader can open them. For a database those are its rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Subpages {
    /// How many there are. 1000 stands for that many or more.
    pub count: SubpageCount,
    /// The first 50 of them, in the order that people see. The tree (`get_page_tree`) has the others.
    pub pages: Vec<Subpage>,
}

impl Subpages {
    /// How many are named.
    pub const MAX_SHOWN: u16 = 50;
}

/// A page with its content as Markdown, and what it takes to go on from there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct MarkdownBody {
    pub id: PageId,
    pub title: PageTitle,
    pub icon: Option<Icon>,
    /// One in the trash can be read, and has to be restored before it can be changed.
    pub state: LiveOrTrashed,
    /// The page that it is in. `null` at the top of a space, and if it is `detached`.
    pub parent_page_id: Option<PageId>,
    /// The space, if the page is at the top of one. This and `parent_page_id` say the place as `move_pages` takes it.
    pub space_id: Option<SpaceId>,
    /// The space that the page is in, at the top or further down. `null` if you cannot open the space.
    pub in_space_id: Option<SpaceId>,
    /// Whether it is in a page that you cannot open.
    pub detached: bool,
    /// From the space down, without the page itself.
    pub path: Vec<PathStep>,
    /// Where a browser opens the page.
    pub url: String,
    /// What its tags are called.
    pub tags: Vec<TagName>,
    pub edited_at: Timestamp,
    pub subpages: Subpages,
    /// Parts belong together if they have the same version: send it as `expected` with the next one. What stands under a
    /// `heading` has a version of its own, which goes only with a `heading`. That version, and the one of a part among
    /// several, does for `exchange` and not for `replace`.
    pub version: MarkdownVersion,
    /// The text of the page, or the `heading` that was asked for with all that stands under it.
    pub markdown: String,
    /// Which part of that text `markdown` is.
    pub part: PartNumber,
    /// How many parts that text has. 1 if `markdown` is all of it, as for whoever asked for no part.
    pub parts: PartNumber,
    /// The headings in that text, with the first of several parts and with no other: at most 100, those of the highest
    /// levels. Each can be asked for as `heading`. Left out if there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headings: Vec<String>,
    /// What this page has and Markdown cannot say, in all of its text. It stays on every block that is not changed.
    pub loses: Vec<MarkdownLoss>,
}

impl MarkdownBody {
    /// The most characters of one part: about as much as a client puts before its model at once.
    pub const PART_CHARS: usize = 40_000;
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

wire_list! {
    /// Pages that have something in common, by id.
    PageList of PageNode, after PageId, at most 100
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
        assert!(version().knows([1, 2, 3, 4, 5, 6, 7, 8]));
        assert!(!version().knows([2, 2, 3, 4, 5, 6, 7, 8]));
        let text = String::from(version());
        assert_eq!(text.len(), 64);
        assert!(text.starts_with(&String::from(version().body())), "{text}");
        assert_eq!(MarkdownVersion::try_from(text.clone()), Ok(version()));
        for bad in [&text[..48], &text.to_uppercase(), &format!("{text}00")] {
            assert!(MarkdownVersion::try_from(bad.to_owned()).is_err(), "{bad}");
        }
    }

    /// Whatever the last bit of the names is.
    #[test]
    fn a_version_says_whether_all_of_the_text_was_read() {
        let body = version().body();
        for last in 0..=u8::MAX {
            let names = [1, 2, 3, 4, 5, 6, 7, last];
            let versions = [
                MarkdownExtent::Page,
                MarkdownExtent::PartOfPage,
                MarkdownExtent::Section,
            ];
            let versions =
                versions.map(|extent| (extent, MarkdownVersion::given(extent, body, names)));
            assert_eq!(versions[0].1, MarkdownVersion::new(body, names));
            assert_eq!(versions[1].1, MarkdownVersion::part(body, names));
            // Another name is another version for whoever reads the parts as well.
            let other = MarkdownVersion::part(body, [9, 2, 3, 4, 5, 6, 7, last]);
            for (extent, version) in versions {
                assert_eq!((version.extent(), version.body()), (extent, body), "{last}");
                let is_whole = extent == MarkdownExtent::Page;
                assert_eq!(version.is_whole(), is_whole, "{last}");
                assert_eq!(version.knows(names), is_whole, "{last}");
                assert!(versions.iter().all(|(_, it)| it.is_of_the_text_of(version)));
                let alike = versions.iter().filter(|(_, it)| *it == version);
                assert_eq!(alike.count(), 1, "{last}");
                assert!(!version.is_of_the_text_of(other) && !other.is_of_the_text_of(version));
            }
        }
        let unread = MarkdownVersion::unread(body);
        assert_eq!(unread.extent(), MarkdownExtent::PartOfPage);
        assert!(!unread.knows([0; 8]));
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
