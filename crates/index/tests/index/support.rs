//! Making pages and ids.

use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use zettel_api::{AccessListId, PageId, SpaceId, UserId};
use zettel_index::{Asker, Comments, Index, Moment, Page, ReadableLists, Tag, Version, Writer};
use zettel_text::{Block, BlockKind};

pub(crate) fn id(number: u32) -> Uuid {
    Uuid::from_u128(number.into())
}

pub(crate) fn day(number: i64) -> Moment {
    (OffsetDateTime::UNIX_EPOCH + Duration::days(number)).into()
}

/// A page with everything that an index knows of one.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Sheet {
    pub(crate) number: u32,
    pub(crate) version: u32,
    pub(crate) list: u32,
    pub(crate) space: u32,
    pub(crate) author: u32,
    /// The number of the page that it is in.
    pub(crate) parent: Option<u32>,
    /// Each is called what [`tag_name`] says.
    pub(crate) tags: Vec<u32>,
    pub(crate) edited: i64,
    pub(crate) created: i64,
    pub(crate) title: String,
    pub(crate) names: Vec<String>,
    /// Headings and texts by turns.
    pub(crate) blocks: Vec<String>,
    pub(crate) comments: Vec<String>,
}

pub(crate) fn tag_name(tag: u32) -> &'static str {
    ["mara", "Wi-Fi", "restoring"]
        .get(usize::try_from(tag).unwrap())
        .unwrap_or(&"other")
}

impl Sheet {
    pub(crate) fn new(number: u32, title: &str) -> Self {
        Self {
            number,
            title: title.to_owned(),
            ..Self::default()
        }
    }

    pub(crate) fn body(&self) -> Vec<Block<'_>> {
        let kinds = [BlockKind::Heading, BlockKind::Text].into_iter().cycle();
        let blocks = kinds.zip(&self.blocks);
        blocks.map(|(kind, text)| Block { kind, text }).collect()
    }

    pub(crate) fn put(&self, writer: &mut Writer) {
        let tags = self.tags.iter().map(|tag| (Tag(id(*tag)), tag_name(*tag)));
        let tags: Vec<(Tag, &str)> = tags.collect();
        let comments: Vec<&str> = self.comments.iter().map(String::as_str).collect();
        let page = Page {
            id: PageId(id(self.number)),
            version: Version(id(self.version)),
            list: AccessListId(id(self.list)),
            space: SpaceId(id(self.space)),
            parent: self.parent.map(|page| PageId(id(page))),
            author: Some(UserId(id(self.author))),
            tags: &tags,
            edited: day(self.edited),
            created: day(self.created),
            title: &self.title,
            names: &self.names,
            body: &self.body(),
            comments: &comments,
            comments_given: zettel_index::Coverage::Whole,
        };
        writer.put(&page).unwrap();
    }
}

/// An index in memory. It is stored after each of `parts` parts.
pub(crate) fn index(sheets: &[Sheet], parts: usize) -> Index {
    let index = Index::in_memory().unwrap();
    let mut writer = index.writer().unwrap();
    for sheets in sheets.chunks(sheets.len().div_ceil(parts).max(1)) {
        sheets.iter().for_each(|sheet| sheet.put(&mut writer));
        writer.commit().unwrap();
    }
    writer.close().unwrap();
    index
}

/// The same for somebody who is not told what people say.
pub(crate) fn lists_without_comments(numbers: impl IntoIterator<Item = u32>) -> ReadableLists {
    let lists = numbers.into_iter().map(|number| AccessListId(id(number)));
    ReadableLists::new(lists, Comments::Withheld)
}

pub(crate) fn lists(numbers: impl IntoIterator<Item = u32>) -> ReadableLists {
    ReadableLists::new(
        numbers.into_iter().map(|number| AccessListId(id(number))),
        Comments::Told,
    )
}

/// Somebody who has nothing to do with any page, on a day.
pub(crate) fn asker(now: i64) -> Asker {
    Asker {
        user: UserId(id(900)),
        now: day(now),
        own: std::iter::empty().collect(),
    }
}
