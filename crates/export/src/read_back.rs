//! Reading the file of a page for Zettel back out of an archive that somebody has sent. It is written piece by
//! piece, and it is read in the same way: first what it says of the page, and then its blocks and its threads
//! one after the other, within the memory that there is for them.
//!
//! Such a file is untrusted. Any bytes at all give what is said here or an error, and take no more memory than
//! the caller allows.

mod meter;
mod properties;
mod shape;

use std::fmt;
use std::io;
use std::slice;

use serde::Deserialize;
use serde::de::value::MapAccessDeserializer;
use serde::de::{
    DeserializeSeed, Deserializer, Error as _, IntoDeserializer as _, MapAccess, SeqAccess, Visitor,
};
use zettel_api::{
    Block, Icon, OtherName, PageId, PageProperty, PageTitle, Placement, Position, SpaceId, TagId,
    Timestamp,
};
use zettel_doc::blocks::held;

use self::meter::{Cost, GROWN, Skipped};
pub use self::meter::{Metered, PageRoom};
use self::properties::{ColumnHeads, ValueHeads};
pub use self::properties::{DatabasePieces, PropertyHead};
use crate::sidecar::{FileRecord, Manifest, NotRead, PageRecord, ThreadRecord, Versions};

/// What the file of a page says of it before what is on it: the fields of a [`PageRecord`] that whoever reads it back has a
/// use for. A test names all of them, so a new one of those needs an answer.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PageHead {
    pub id: PageId,
    pub path: String,
    pub space_id: Option<SpaceId>,
    pub parent_id: Option<PageId>,
    pub placement: Placement,
    pub position: Option<Position>,
    pub title: PageTitle,
    pub other_names: Vec<OtherName>,
    pub icon: Option<Icon>,
    pub tags: Vec<TagId>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub files: Vec<FileRecord>,
    /// The properties that the page has a value of. The values come with its page.
    #[serde(skip)]
    pub properties: Vec<PropertyHead>,
    /// For a database, its columns. The rest of what it is made of comes with its page.
    #[serde(skip)]
    pub database: Option<Vec<PropertyHead>>,
}

/// What is on a page, and what is said about it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PagePieces {
    /// `None` for a page whose content could not be read when it was exported.
    pub blocks: Option<Vec<Block>>,
    pub properties: Vec<PageProperty>,
    /// How many properties the file has beside those.
    pub properties_left_out: usize,
    /// `None` for a page that is no database.
    pub database: Option<DatabasePieces>,
    pub threads: Vec<ThreadRecord>,
    /// How many comments there are in the file that are not in `threads`, because there was no room for them or the file is
    /// damaged there.
    pub comments_left_out: usize,
    /// Whether something after the content is damaged. Nobody knows what was there.
    pub is_damaged: bool,
}

/// Why there is nothing of a file for Zettel.
#[derive(Debug, thiserror::Error)]
pub enum PageNotRead {
    #[error(transparent)]
    Damaged(#[from] NotRead),
    /// The archive could not be read any more, or says that these are not the bytes that were packed.
    #[error("a file for Zettel could not be read to its end")]
    Read(#[source] io::Error),
    #[error("it takes more memory than there is for it")]
    NoRoom,
}

impl Manifest {
    /// Reads `zettel/export.json`. Says as well how much memory it takes, about.
    ///
    /// # Errors
    ///
    /// [`PageNotRead`], also for one of a version that this program does not know.
    pub fn read(json: Metered<'_>) -> Result<(Self, usize), PageNotRead> {
        json.whole()
    }

    /// Whether this is the manifest of a later version of Zettel than this one: of another version of the format, or with
    /// blocks that this one does not know. Then nothing of the archive can be read as it is meant.
    #[must_use]
    pub fn is_newer(json: Metered<'_>) -> bool {
        let said = json.whole::<Versions>();
        said.is_ok_and(|(said, _held)| said.is_newer())
    }
}

impl PageRecord {
    /// Reads what the file of a page says of it, and nothing of what is on it.
    ///
    /// # Errors
    ///
    /// [`PageNotRead`]. Whether the archive has the bytes that were packed is found out when the rest is read.
    pub fn read_head(json: Metered<'_>) -> Result<PageHead, PageNotRead> {
        let cost = Cost::within(json.room());
        let mut head = None;
        let read = {
            let mut json = serde_json::Deserializer::from_reader(json.meter(&cost));
            json.deserialize_map(HeadOf {
                cost: &cost,
                to: &mut head,
            })
        };
        match (head, read) {
            _ if cost.is_spent() => Err(PageNotRead::NoRoom),
            // It ends where the content begins, which is no end for the parser.
            (Some(head), _) => Ok(head),
            (None, Err(error)) => Err(failed(error)),
            (None, Ok(())) => Err(damaged("a page lacks what belongs to it")),
        }
    }

    /// Reads what is on a page, and its threads, to the end of the file.
    ///
    /// # Errors
    ///
    /// [`PageNotRead`]. If the JSON is damaged only after the content, that is no error: the blocks are given, with the threads
    /// before the damage, and [`PagePieces::is_damaged`] says so. Of a file whose bytes are not those that were packed nothing is
    /// given: they can be anything.
    pub fn read_pieces(json: Metered<'_>) -> Result<PagePieces, PageNotRead> {
        let room = json.room();
        let read = Read::of(json, Wanted::All);
        if read.is_spent && !(read.has_content && room.is_last) {
            return Err(PageNotRead::NoRoom);
        }
        read.ended?;
        match read.parsed {
            Ok(()) if read.has_content => Ok(read.pieces),
            Ok(()) => Err(damaged("a page says nothing of its content")),
            // What people wrote on the page counts more than how much was said about it.
            Err(_no_room) if read.is_spent => Ok(read.pieces),
            // Its text is whole, and somebody would miss it more than what was said about it.
            Err(error) if read.has_content && !error.is_io() => Ok(PagePieces {
                is_damaged: true,
                ..read.pieces
            }),
            Err(error) => Err(failed(error)),
        }
    }

    /// Reads what a page has beside its content, for one whose content cannot be on a page: its properties, and what was said
    /// about it. As much as there is room for: the rest is counted. Without any room it only counts.
    #[must_use]
    pub fn read_beside_content(json: Metered<'_>) -> PagePieces {
        let read = Read::of(json, Wanted::BesideContent);
        match read.ended {
            Ok(()) => PagePieces {
                is_damaged: read.parsed.is_err() && !read.is_spent,
                ..read.pieces
            },
            // These may be other words than somebody has written.
            Err(_not_these_bytes) => read.pieces.only_counted(),
        }
    }
}

impl PagePieces {
    /// Of a file whose bytes are others: what there was, and nothing of it.
    fn only_counted(self) -> Self {
        let parts = |it: DatabasePieces| it.columns.len() + it.views.len() + it.left_out;
        Self {
            blocks: None,
            properties_left_out: self.properties_left_out + self.properties.len(),
            properties: Vec::new(),
            database: self.database.map(|it| DatabasePieces {
                left_out: parts(it),
                ..DatabasePieces::default()
            }),
            comments_left_out: self.comments_left_out + said(&self.threads),
            threads: Vec::new(),
            is_damaged: true,
        }
    }

    /// Notes what the file has beside what is here.
    fn count(&mut self, cost: &Cost) {
        let there = cost.counted();
        self.comments_left_out = there.comments.saturating_sub(said(&self.threads));
        self.properties_left_out = there.properties.saturating_sub(self.properties.len());
        if there.is_database {
            let found = self.database.get_or_insert_default();
            let read = found.columns.len() + found.views.len();
            found.left_out = there.of_database.saturating_sub(read);
        }
    }
}

fn said(threads: &[ThreadRecord]) -> usize {
    threads.iter().map(|thread| thread.comments.len()).sum()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wanted {
    All,
    BesideContent,
}

/// What came of reading the file of a page to its end.
struct Read {
    pieces: PagePieces,
    has_content: bool,
    is_spent: bool,
    parsed: serde_json::Result<()>,
    ended: Result<(), PageNotRead>,
}

impl Read {
    fn of(json: Metered<'_>, wanted: Wanted) -> Self {
        let cost = Cost::within(json.room());
        let mut meter = json.meter(&cost);
        let mut pieces = PagePieces::default();
        let mut has_content = false;
        let parsed = {
            let mut json = serde_json::Deserializer::from_reader(&mut meter);
            let page = PageOf {
                cost: &cost,
                wanted,
                pieces: &mut pieces,
                has_content: &mut has_content,
            };
            json.deserialize_map(page).and_then(|()| json.end())
        };
        let is_spent = cost.is_spent();
        // Whatever was wrong: a file whose bytes are others says so at its end alone.
        let ended = meter.finish();
        pieces.count(&cost);
        Self {
            pieces,
            has_content,
            is_spent,
            parsed,
            ended,
        }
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

/// Reads the fields before the content, and ends there.
struct HeadOf<'a> {
    cost: &'a Cost,
    to: &'a mut Option<PageHead>,
}

impl<'de> Visitor<'de> for HeadOf<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the file of a page")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<(), A::Error> {
        let (mut database, mut properties) = (None, Vec::new());
        let before = BeforeContent {
            map,
            cost: self.cost,
            has_files: false,
            database: &mut database,
            properties: &mut properties,
        };
        let head = PageHead::deserialize(MapAccessDeserializer::new(before))?;
        *self.to = Some(PageHead {
            properties,
            database,
            ..head
        });
        Ok(())
    }
}

/// The fields of the file of a page without what is on it. The files, and what the page has of properties, are the last ones
/// before that: whoever wrote it in another order has the content passed over.
struct BeforeContent<'a, A> {
    map: A,
    cost: &'a Cost,
    has_files: bool,
    /// Both are read here: of each property there is only what it is called.
    database: &'a mut Option<Vec<PropertyHead>>,
    properties: &'a mut Vec<PropertyHead>,
}

impl<'de, A: MapAccess<'de>> MapAccess<'de> for BeforeContent<'_, A> {
    type Error = A::Error;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, A::Error> {
        while let Some(field) = self.map.next_key::<String>()? {
            match &*field {
                "content" if self.has_files => return Ok(None),
                "content" | "threads" => self.map.next_value_seed(Skipped(self.cost))?,
                "properties" => {
                    *self.properties = self.map.next_value_seed(ValueHeads(self.cost))?;
                }
                "database" => {
                    *self.database = self.map.next_value_seed(ColumnHeads(self.cost))?;
                }
                name => {
                    self.has_files |= name == "files";
                    return seed.deserialize(field.into_deserializer()).map(Some);
                }
            }
        }
        Ok(None)
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, A::Error> {
        self.map.next_value_seed(seed)
    }
}

/// The fields of the file of a page that are not in its head.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(field_identifier, rename_all = "snake_case")]
enum Field {
    Properties,
    Database,
    Content,
    Threads,
    #[serde(other)]
    Other,
}

/// Reads what a page has of properties, the content and the threads.
struct PageOf<'a> {
    cost: &'a Cost,
    wanted: Wanted,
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
                Field::Content if self.wanted == Wanted::All => {
                    self.pieces.blocks = map.next_value_seed(ContentOf(self.cost))?;
                    *self.has_content = true;
                }
                Field::Threads => map.next_value_seed(Each {
                    to: &mut self.pieces.threads,
                    cost: self.cost,
                    // As JSON, and that is longer than what is made of it.
                    takes: |_thread, bytes| {
                        bytes.saturating_mul(2) + GROWN * size_of::<ThreadRecord>()
                    },
                })?,
                Field::Properties | Field::Database | Field::Content | Field::Other => {
                    properties::read(&mut map, field, (&mut *self.pieces, self.cost))?;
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
                            held(slice::from_ref(block)) + GROWN * size_of::<Block>()
                        },
                    })?;
                    blocks = Some(found);
                }
                ContentField::Other => map.next_value_seed(Skipped(self.0))?,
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
