//! The numbers of the pages in one segment.

use std::fmt;
use std::sync::Arc;

use tantivy::columnar::{self, Cardinality, ColumnValues};
use tantivy::{DocId, SegmentReader};
use uuid::Uuid;
use zettel_api::PageId;
use zettel_find::Content;
use zettel_find::constants::COPY_WORDS;

use crate::bounds::Coverage;
use crate::page::{Moment, Version};
use crate::schema::NUMBERS;

type Column<T> = Arc<dyn ColumnValues<T>>;

/// They are given for any page, readable or not: who asks has to know that the page may be read.
#[derive(Clone)]
pub(crate) struct Columns {
    page: [Column<u64>; 2],
    parent: [Column<u64>; 2],
    version: [Column<u64>; 2],
    edited: Column<i64>,
    created: Column<i64>,
    words: Column<u64>,
    before_text: Column<u64>,
    named: Column<u64>,
    in_part: Column<u64>,
    content: Column<u64>,
}

/// A page's place in the order of ids.
pub(crate) type Key = [u64; 2];

/// The parent of a page at the top of a space. It is the id of no page.
pub(crate) const NOWHERE: Key = [0, 0];

impl Columns {
    pub(crate) fn open(segment: &SegmentReader) -> tantivy::Result<Self> {
        let fields = segment.fast_fields();
        let number = |name: &str| tantivy::Result::Ok(values(fields.u64(name)?));
        let time = |name: &str| tantivy::Result::Ok(values(fields.i64(name)?));
        let id = |[high, low]: [&str; 2]| tantivy::Result::Ok([number(high)?, number(low)?]);
        Ok(Self {
            page: id(NUMBERS.page)?,
            parent: id(NUMBERS.parent)?,
            version: id(NUMBERS.version)?,
            edited: time(NUMBERS.edited)?,
            created: time(NUMBERS.created)?,
            words: number(NUMBERS.words)?,
            before_text: number(NUMBERS.before_text)?,
            named: number(NUMBERS.named)?,
            in_part: number(NUMBERS.in_part)?,
            content: number(NUMBERS.content)?,
        })
    }

    pub(crate) fn key(&self, doc: DocId) -> Key {
        self.page.each_ref().map(|half| half.get_val(doc))
    }

    /// The page that it is in. `None` at the top of a space.
    pub(crate) fn parent(&self, doc: DocId) -> Option<Key> {
        let parent = self.parent.each_ref().map(|half| half.get_val(doc));
        (parent != NOWHERE).then_some(parent)
    }

    pub(crate) fn page(&self, doc: DocId) -> PageId {
        page_of(self.key(doc))
    }

    pub(crate) fn version(&self, doc: DocId) -> Version {
        let [high, low] = self.version.each_ref().map(|half| half.get_val(doc));
        Version(Uuid::from_u64_pair(high, low))
    }

    pub(crate) fn edited(&self, doc: DocId) -> Moment {
        Moment(self.edited.get_val(doc))
    }

    pub(crate) fn created(&self, doc: DocId) -> Moment {
        Moment(self.created.get_val(doc))
    }

    /// The length of the text.
    pub(crate) fn words(&self, doc: DocId) -> u32 {
        u32::try_from(self.words.get_val(doc)).unwrap_or(u32::MAX)
    }

    /// The last place that is before the text, among those that [`Places`](crate::places::Places) gives.
    pub(crate) fn before_text(&self, doc: DocId) -> u32 {
        u32::try_from(self.before_text.get_val(doc)).unwrap_or(u32::MAX)
    }

    pub(crate) fn coverage(&self, doc: DocId) -> Coverage {
        if self.in_part.get_val(doc) == 0 {
            Coverage::Whole
        } else {
            Coverage::InPart
        }
    }

    pub(crate) fn content(&self, doc: DocId) -> Content {
        Content {
            number: self.content.get_val(doc),
            is_little: self.words(doc) < COPY_WORDS,
        }
    }

    /// The length of the shortest name.
    pub(crate) fn named(&self, doc: DocId) -> usize {
        usize::try_from(self.named.get_val(doc)).unwrap_or(usize::MAX)
    }
}

fn values<T>(column: columnar::Column<T>) -> Column<T>
where
    T: PartialOrd + fmt::Debug + Copy + Default + Send + Sync + 'static,
{
    match column.get_cardinality() {
        // Every page has one, so there is nothing to look up first.
        Cardinality::Full => column.values,
        Cardinality::Optional | Cardinality::Multivalued => {
            column.first_or_default_col(T::default())
        }
    }
}

pub(crate) fn page_of([high, low]: Key) -> PageId {
    PageId(Uuid::from_u64_pair(high, low))
}

pub(crate) fn key_of(PageId(id): PageId) -> Key {
    id.as_u64_pair().into()
}

impl fmt::Debug for Columns {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Columns").finish_non_exhaustive()
    }
}
