//! Reading the file of a page for Zettel back out of an archive that somebody has sent. It is written piece by
//! piece, and it is read in the same way: first what it says of the page, and then its blocks and its threads
//! one after the other, within the memory that there is for them.
//!
//! Such a file is untrusted. Any bytes at all give what is said here or an error, and take no more memory than
//! the caller allows.

mod meter;

use std::fmt;
use std::io::{self, Read};
use std::slice;

use serde::Deserialize;
use serde::de::{
    DeserializeSeed, Deserializer, Error as _, IgnoredAny, MapAccess, SeqAccess, Visitor,
};
use zettel_api::{Block, Icon, OtherName, PageId, PageTitle, Position, SpaceId, TagId, Timestamp};
use zettel_doc::blocks::held;

use self::meter::{Cost, Meter};
use crate::sidecar::{FileRecord, NotRead, PageRecord, ThreadRecord};

/// The longest beginning of such a file that is read for what it says of the page: a page with as many files as a
/// page may have, with the longest names, has less.
const LONGEST_HEAD: u64 = 4 << 20;

/// How often a list has room for its items beside that for the items: it doubles, and is there twice for a moment.
const GROWING: usize = 2;

/// What the file of a page says of it before what is on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageHead {
    pub id: PageId,
    pub path: String,
    pub space_id: Option<SpaceId>,
    pub parent_id: Option<PageId>,
    pub position: Option<Position>,
    pub title: PageTitle,
    pub other_names: Vec<OtherName>,
    pub icon: Option<Icon>,
    pub tags: Vec<TagId>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub files: Vec<FileRecord>,
}

/// What is on a page, and what is said about it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PagePieces {
    /// `None` for a page whose content could not be read when it was exported.
    pub blocks: Option<Vec<Block>>,
    pub threads: Vec<ThreadRecord>,
    /// The file is damaged somewhere in its threads, or there was no room for all of them: those before that are here.
    pub lacks_threads: bool,
}

/// The memory for reading a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageRoom {
    /// For what is read, once it is there.
    pub kept: usize,
    /// For that and for what is only there while it is read.
    pub all: usize,
    /// Whether there will never be more. Then a page comes without the threads that there is no room for.
    pub is_last: bool,
}

/// Why there is nothing of a page.
#[derive(Debug, thiserror::Error)]
pub enum PageNotRead {
    #[error(transparent)]
    Damaged(#[from] NotRead),
    /// The archive could not be read any more, or says that these are not the bytes that were packed.
    #[error("the file of a page could not be read to its end")]
    Read(#[source] io::Error),
    #[error("it takes more memory than there is for it")]
    NoRoom,
}

impl PageRecord {
    /// Reads what the file of a page says of it, and nothing of what is on it.
    ///
    /// # Errors
    ///
    /// [`PageNotRead::Damaged`] if it is not that, and [`PageNotRead::Read`] if `json` cannot be read.
    pub fn read_head(json: impl Read) -> Result<PageHead, PageNotRead> {
        let mut found = Found::default();
        let mut json = serde_json::Deserializer::from_reader(json.take(LONGEST_HEAD));
        let read = json.deserialize_map(HeadOf(&mut found));
        match (found.head(), read) {
            // It ends where the content begins.
            (Some(head), _) => Ok(head),
            (None, Err(error)) => Err(failed(error)),
            (None, Ok(())) => Err(damaged("a page lacks what belongs to it")),
        }
    }

    /// Reads what is on a page, and its threads, to the end of the file, within the memory that `room` says, about.
    ///
    /// # Errors
    ///
    /// [`PageNotRead`]. What was read of a file with a damaged end is not given: it can be anything.
    pub fn read_pieces(mut json: impl Read, room: PageRoom) -> Result<PagePieces, PageNotRead> {
        let cost = Cost::within(room);
        let mut pieces = PagePieces::default();
        let mut has_content = false;
        let read = {
            let metered = Meter::new(&mut json, &cost);
            let mut json = serde_json::Deserializer::from_reader(metered);
            let page = PageOf {
                cost: &cost,
                pieces: &mut pieces,
                has_content: &mut has_content,
            };
            json.deserialize_map(page).and_then(|()| json.end())
        };
        // What people wrote on the page counts more than how much was said about it.
        let are_threads_left = cost.is_spent() && has_content && room.is_last;
        if cost.is_spent() && !are_threads_left {
            return Err(PageNotRead::NoRoom);
        }
        match read {
            Ok(()) if has_content => {}
            Ok(()) => return Err(damaged("a page says nothing of its content")),
            // Its text is whole, and somebody would miss it more than what was said about it.
            Err(error) if has_content && (are_threads_left || !error.is_io()) => {
                pieces.lacks_threads = true;
            }
            Err(error) => return Err(failed(error)),
        }
        // Only at its end is it certain that these are the bytes that were packed.
        io::copy(&mut json, &mut io::sink()).map_err(PageNotRead::Read)?;
        Ok(pieces)
    }
}

fn failed(error: serde_json::Error) -> PageNotRead {
    match error.is_io() {
        true => PageNotRead::Read(error.into()),
        false => PageNotRead::Damaged(error.into()),
    }
}

fn damaged(why: &'static str) -> PageNotRead {
    PageNotRead::Damaged(serde_json::Error::custom(why).into())
}

/// The fields of the file of a page.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(field_identifier, rename_all = "snake_case")]
enum Field {
    Id,
    Path,
    SpaceId,
    ParentId,
    Position,
    Title,
    OtherNames,
    Icon,
    Tags,
    CreatedAt,
    UpdatedAt,
    Files,
    Content,
    Threads,
    #[serde(other)]
    Other,
}

/// What was found of a page so far.
#[derive(Debug, Default)]
struct Found {
    id: Option<PageId>,
    path: Option<String>,
    space_id: Option<SpaceId>,
    parent_id: Option<PageId>,
    position: Option<Position>,
    title: Option<PageTitle>,
    other_names: Option<Vec<OtherName>>,
    icon: Option<Icon>,
    tags: Option<Vec<TagId>>,
    created_at: Option<Timestamp>,
    updated_at: Option<Timestamp>,
    files: Option<Vec<FileRecord>>,
}

impl Found {
    fn is_whole(&self) -> bool {
        let is_named = self.id.is_some() && self.path.is_some() && self.title.is_some();
        let is_dated = self.created_at.is_some() && self.updated_at.is_some();
        is_named
            && is_dated
            && self.other_names.is_some()
            && self.tags.is_some()
            && self.files.is_some()
    }

    fn head(self) -> Option<PageHead> {
        Some(PageHead {
            id: self.id?,
            path: self.path?,
            space_id: self.space_id,
            parent_id: self.parent_id,
            position: self.position,
            title: self.title?,
            other_names: self.other_names?,
            icon: self.icon,
            tags: self.tags?,
            created_at: self.created_at?,
            updated_at: self.updated_at?,
            files: self.files?,
        })
    }
}

/// Reads the fields before the content, and ends there.
struct HeadOf<'a>(&'a mut Found);

impl<'de> Visitor<'de> for HeadOf<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the file of a page")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        let found = self.0;
        while let Some(field) = map.next_key()? {
            match field {
                Field::Id => found.id = Some(map.next_value()?),
                Field::Path => found.path = Some(map.next_value()?),
                Field::SpaceId => found.space_id = map.next_value()?,
                Field::ParentId => found.parent_id = map.next_value()?,
                Field::Position => found.position = map.next_value()?,
                Field::Title => found.title = Some(map.next_value()?),
                Field::OtherNames => found.other_names = Some(map.next_value()?),
                Field::Icon => found.icon = map.next_value()?,
                Field::Tags => found.tags = Some(map.next_value()?),
                Field::CreatedAt => found.created_at = Some(map.next_value()?),
                Field::UpdatedAt => found.updated_at = Some(map.next_value()?),
                Field::Files => found.files = Some(map.next_value()?),
                Field::Content if found.is_whole() => {
                    return Err(A::Error::custom("the content is not read now"));
                }
                Field::Content | Field::Threads | Field::Other => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        Ok(())
    }
}

/// Reads the content and the threads.
struct PageOf<'a> {
    cost: &'a Cost,
    pieces: &'a mut PagePieces,
    has_content: &'a mut bool,
}

impl<'de> Visitor<'de> for PageOf<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the file of a page")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        while let Some(field) = map.next_key()? {
            match field {
                Field::Content => {
                    self.pieces.blocks = map.next_value_seed(ContentOf(self.cost))?;
                    *self.has_content = true;
                }
                Field::Threads => map.next_value_seed(Each {
                    to: &mut self.pieces.threads,
                    cost: self.cost,
                    // As JSON, and that is longer than what is made of it.
                    takes: |_thread, bytes| bytes.saturating_mul(2),
                })?,
                Field::Id
                | Field::Path
                | Field::SpaceId
                | Field::ParentId
                | Field::Position
                | Field::Title
                | Field::OtherNames
                | Field::Icon
                | Field::Tags
                | Field::CreatedAt
                | Field::UpdatedAt
                | Field::Files
                | Field::Other => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
            self.cost.settle(0);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(field_identifier, rename_all = "snake_case")]
enum ContentField {
    State,
    Blocks,
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ContentState {
    Whole,
    Damaged,
}

/// Reads what a [`PageContent`](crate::PageContent) is written as, a block at a time.
struct ContentOf<'a>(&'a Cost);

impl<'de> DeserializeSeed<'de> for ContentOf<'_> {
    type Value = Option<Vec<Block>>;

    fn deserialize<D: Deserializer<'de>>(self, json: D) -> Result<Self::Value, D::Error> {
        json.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for ContentOf<'_> {
    type Value = Option<Vec<Block>>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the content of a page")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let (mut state, mut blocks) = (None, None);
        while let Some(field) = map.next_key()? {
            match field {
                ContentField::State => state = Some(map.next_value::<ContentState>()?),
                ContentField::Blocks => {
                    let mut found = Vec::new();
                    map.next_value_seed(Each {
                        to: &mut found,
                        cost: self.0,
                        takes: |block, _bytes| {
                            held(slice::from_ref(block)) + GROWING * size_of::<Block>()
                        },
                    })?;
                    blocks = Some(found);
                }
                ContentField::Other => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        match state.ok_or_else(|| A::Error::missing_field("state"))? {
            ContentState::Damaged => Ok(None),
            ContentState::Whole => match blocks {
                Some(blocks) => Ok(Some(blocks)),
                None => Err(A::Error::missing_field("blocks")),
            },
        }
    }
}

/// Reads a list one item after the other, and says what each of them takes once it is there.
struct Each<'a, T> {
    to: &'a mut Vec<T>,
    cost: &'a Cost,
    /// What an item takes from now on, by itself and by how many bytes it was.
    takes: fn(&T, usize) -> usize,
}

impl<'de, T: Deserialize<'de>> DeserializeSeed<'de> for Each<'_, T> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, json: D) -> Result<(), D::Error> {
        json.deserialize_seq(self)
    }
}

impl<'de, T: Deserialize<'de>> Visitor<'de> for Each<'_, T> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a list")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut list: A) -> Result<(), A::Error> {
        while let Some(item) = list.next_element()? {
            self.cost.settle((self.takes)(&item, self.cost.bytes()));
            self.to.push(item);
        }
        Ok(())
    }
}
