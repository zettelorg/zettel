//! What is on a page, as programs read and write it.

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::blocks::small_number;
use crate::{
    Block, BodyPoint, Icon, LiveOrTrashed, MarkdownLoss, PageId, PageNode, PageTitle, PathStep,
    SubpageCount, TagName, TextExchange, Timestamp,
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

/// What to do with the content of a page. A block that has the id of one on the page takes its place; one
/// without an id is new, unless it equals a block that is there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum WriteBody {
    /// Adds them at the end.
    Append { blocks: Vec<Block> },
    /// Makes them all there is. `expected` is the version that was read, and nothing is written if the
    /// page has another one by now. `null` replaces whatever is there, and has to be said.
    Replace {
        blocks: Vec<Block>,
        #[serde(deserialize_with = "decided")]
        #[schema(required = true)]
        expected: Option<PageVersion>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct WrittenBody {
    /// The version with the change. After `append` it does not do as `expected`: somebody else may have
    /// written something that the caller has not read. Read the page to replace it.
    pub version: PageVersion,
}

crate::newtypes::wire_bytes! {
    /// Which Markdown of a page somebody has read: the version of the page, which titles of pages
    /// and names of people stood in it, and whether that was all of it. The names belong to the text too: written
    /// back after such a title has changed, the old one would be taken for words of the author.
    MarkdownVersion {
        bytes: 32,
        digits: 64,
        pattern: "^[0-9a-f]{64}$",
        what: "a version of the Markdown of a page",
    }
}

impl MarkdownVersion {
    /// In the last byte: whoever has this version was given the whole text.
    const WHOLE: u8 = 1;

    /// For somebody who was given the whole text. `names` is the fingerprint of the names in it.
    #[must_use]
    pub fn new(body: PageVersion, names: [u8; 8]) -> Self {
        let Self(mut bytes) = Self::part(body, names);
        bytes[Self::BYTES - 1] |= Self::WHOLE;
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
        bytes[Self::BYTES - 1] &= !Self::WHOLE;
        Self(bytes)
    }

    /// The same for somebody who was given nothing of it, and may not know what else is on the page.
    #[must_use]
    pub fn unread(body: PageVersion) -> Self {
        Self::part(body, [0; 8])
    }

    /// Whether both are of the same text, with the same names in it, however much of it was read.
    #[must_use]
    pub fn is_of_the_text_of(self, other: Self) -> bool {
        let without_the_bit = |Self(mut bytes): Self| {
            bytes[Self::BYTES - 1] &= !Self::WHOLE;
            bytes
        };
        without_the_bit(self) == without_the_bit(other)
    }

    /// The version of the page.
    #[must_use]
    pub fn body(self) -> PageVersion {
        let [body @ .., _, _, _, _, _, _, _, _] = self.0;
        body.into()
    }

    /// Whether it is of the whole text.
    #[must_use]
    pub fn is_whole(self) -> bool {
        self.0[Self::BYTES - 1] & Self::WHOLE == Self::WHOLE
    }

    /// Whether whoever has it was given the whole text with just these names in it.
    #[must_use]
    pub fn knows(self, names: [u8; 8]) -> bool {
        self == Self::new(self.body(), names)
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
    /// From the space down, without the page itself.
    pub path: Vec<PathStep>,
    /// Where a browser opens the page.
    pub url: String,
    /// What its tags are called.
    pub tags: Vec<TagName>,
    pub edited_at: Timestamp,
    pub subpages: Subpages,
    /// Parts belong together if they have the same version: send it as `expected` with the next one. That of one part among
    /// several does for `exchange` and not for `replace`.
    pub version: MarkdownVersion,
    pub markdown: String,
    /// Which part of the text `markdown` is.
    pub part: PartNumber,
    /// How many parts the text has. 1 if `markdown` is all of it, as for whoever asked for no part.
    pub parts: PartNumber,
    /// What this page has and Markdown cannot say, in all of its parts. It stays on every block that is not changed.
    pub loses: Vec<MarkdownLoss>,
}

impl MarkdownBody {
    /// The most characters of one part: about as much as a client puts before its model at once.
    pub const PART_CHARS: usize = 40_000;
}

/// What to do with the content of a page, in Markdown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum WriteMarkdown {
    /// Adds it at the end.
    Append {
        #[schema(max_length = 8_388_608)]
        markdown: String,
    },
    /// Makes it all there is. What is as before keeps all it has, also what Markdown cannot say.
    /// `expected` is the version that was read, and nothing is written if the page or a name in it has
    /// changed since. `null` replaces whatever is there, and has to be said.
    Replace {
        #[schema(max_length = 8_388_608)]
        markdown: String,
        #[serde(deserialize_with = "decided")]
        #[schema(required = true)]
        expected: Option<MarkdownVersion>,
    },
    /// Changes 1 to 50 pieces of the text and leaves the rest alone. Each `old` has to occur exactly once
    /// in the Markdown that was read, and no two may overlap.
    Exchange {
        pieces: Vec<TextExchange>,
        expected: MarkdownVersion,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct WrittenMarkdown {
    /// The version with the change. After `append`, and when a name in the text has changed since it was read,
    /// it only does for the next `exchange`. Before a `replace` the page has to be read: it has something
    /// in it that the caller may not know.
    pub version: MarkdownVersion,
    /// What the Markdown said and a page cannot hold, and what changed blocks had to give up.
    pub lost: Vec<MarkdownLoss>,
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

/// One part of a list of pages, by id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PageList {
    pub pages: Vec<PageNode>,
    /// The last id of this part, to ask for the next one with; `null` on the last part.
    pub next: Option<PageId>,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    PageBody::export_all(config)?;
    WriteBody::export_all(config)?;
    WrittenBody::export_all(config)?;
    MarkdownBody::export_all(config)?;
    WriteMarkdown::export_all(config)?;
    WrittenMarkdown::export_all(config)?;
    LastGoodBody::export_all(config)?;
    RecoverBody::export_all(config)?;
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
            let (whole, part) = (
                MarkdownVersion::new(body, names),
                MarkdownVersion::part(body, names),
            );
            assert!(whole.is_whole() && whole.knows(names), "{last}");
            assert!(!part.is_whole() && !part.knows(names), "{last}");
            assert_eq!((whole.body(), part.body()), (body, body));
            assert!(whole.is_of_the_text_of(part) && part.is_of_the_text_of(whole));
            // Another name is another version for whoever reads the parts as well.
            let other = MarkdownVersion::part(body, [9, 2, 3, 4, 5, 6, 7, last]);
            assert_ne!(part, other);
            assert!(!whole.is_of_the_text_of(other) && !other.is_of_the_text_of(part));
        }
        let unread = MarkdownVersion::unread(body);
        assert!(!unread.is_whole() && !unread.knows([0; 8]));
    }

    #[test]
    fn what_to_do_is_named_beside_its_data() {
        let piece = TextExchange {
            old: "a".to_owned(),
            new: "b".to_owned(),
        };
        let exchange = WriteMarkdown::Exchange {
            pieces: vec![piece],
            expected: version(),
        };
        let expected = json!({
            "mode": "exchange",
            "pieces": [{ "old": "a", "new": "b" }],
            "expected": String::from(version()),
        });
        assert_eq!(serde_json::to_value(&exchange).unwrap(), expected);
        assert_eq!(
            serde_json::from_value::<WriteMarkdown>(expected).unwrap(),
            exchange
        );
    }

    #[test]
    fn the_pieces_of_a_text_need_the_version_they_are_from() {
        let pieces = json!({ "mode": "exchange", "pieces": [], "expected": null });
        assert!(serde_json::from_value::<WriteMarkdown>(pieces).is_err());
    }

    /// Whoever leaves it out may not know that they replace what somebody else has written.
    #[test]
    fn whatever_is_there_is_replaced_only_for_somebody_who_says_so() {
        fn is_asked_for<T: serde::de::DeserializeOwned + ToSchema>(
            field: &str,
            whole: &serde_json::Value,
        ) {
            assert!(
                serde_json::from_value::<T>(whole.clone()).is_ok(),
                "{whole}"
            );
            let mut without = whole.clone();
            without.as_object_mut().unwrap().remove(field);
            let refused = serde_json::from_value::<T>(without).err().unwrap();
            assert!(refused.to_string().contains(field), "{refused}");
            // An AI client knows only the document.
            let schema = serde_json::to_string(&T::schema()).unwrap();
            let required = schema.split("\"required\":[").skip(1);
            let mut required = required.filter_map(|rest| rest.split(']').next());
            let name = format!("\"{field}\"");
            assert!(required.any(|names| names.contains(&name)), "{schema}");
        }
        let blocks = json!({ "mode": "replace", "blocks": [], "expected": null });
        is_asked_for::<WriteBody>("expected", &blocks);
        let markdown = json!({ "mode": "replace", "markdown": "", "expected": null });
        is_asked_for::<WriteMarkdown>("expected", &markdown);
        is_asked_for::<RecoverBody>("from", &json!({ "from": null }));
    }
}
