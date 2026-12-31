//! For whom a search is, and which pages it is limited to.

use std::collections::HashMap;
use std::ops::Range;

use tantivy::DocId;
use uuid::Uuid;
use zettel_api::{PageId, SpaceId, UserId};
use zettel_find::{Authorship, Days, Favourite, Standing, Visits};

use crate::docs::Docs;
use crate::page::{Moment, Tag};
use crate::schema::Fields;
use crate::segment::Segment;

/// Who searches.
#[derive(Debug, Clone)]
pub struct Asker {
    pub user: UserId,
    pub now: Moment,
    /// The pages that this person opened lately or marked.
    pub own: HashMap<PageId, OwnPage>,
}

/// What the person who searches has to do with a page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OwnPage {
    pub visits: Option<Visits>,
    pub favourite: Favourite,
}

/// Which pages may be found. Filters of one kind widen each other, and different kinds narrow. A list that
/// is empty is no filter. One that names something this person cannot see finds nothing.
#[derive(Debug, Clone, Default)]
pub struct Filters {
    /// Only these pages. An empty set lets none through.
    pub among: Option<Vec<PageId>>,
    pub spaces: Vec<SpaceId>,
    pub authors: Vec<UserId>,
    pub tags: Vec<Tag>,
    pub edited: Vec<Range<Moment>>,
    pub created: Vec<Range<Moment>>,
    pub look_in: LookIn,
}

/// Where words are looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LookIn {
    /// Titles, other names, texts, the names of tags, and what people say about a page, for whoever is told of that.
    #[default]
    Everything,
    /// Titles and other names.
    Titles,
}

/// The pages of one segment that may be found, and what the person has to do with them.
#[derive(Debug)]
pub(crate) struct Within {
    pub(crate) docs: Docs,
    own: HashMap<DocId, OwnPage>,
    /// The pages in `own`, which is quicker to ask.
    is_own: Docs,
    authored: Docs,
    now: Moment,
}

impl Within {
    pub(crate) fn new(
        segment: &Segment,
        fields: &Fields,
        filters: &Filters,
        asker: &Asker,
    ) -> tantivy::Result<Self> {
        let mut own = HashMap::new();
        let mut is_own = segment.no_docs();
        for (page, what) in &asker.own {
            let docs = segment.with_any(fields.page, &[page.0])?;
            is_own.join(&docs);
            own.extend(docs.iter().map(|doc| (doc, *what)));
        }
        Ok(Self {
            docs: filtered(segment, fields, filters)?,
            own,
            is_own,
            authored: segment.with_any(fields.author, &[asker.user.0])?,
            now: asker.now,
        })
    }

    /// Where a page stands for this person, as far as the index knows: not how deep in the tree it is.
    pub(crate) fn standing(&self, segment: &Segment, doc: DocId) -> Standing {
        let own = self.is_own.has(doc).then(|| self.own.get(&doc)).flatten();
        let days = segment.columns.edited(doc).days_until(self.now);
        Standing {
            age: Days::new(days),
            visits: own.and_then(|own| own.visits),
            favourite: own.map_or(Favourite::No, |own| own.favourite),
            author: if self.authored.has(doc) {
                Authorship::Own
            } else {
                Authorship::Other
            },
            depth: 0,
        }
    }
}

/// The readable pages of a segment that the filters let through.
pub(crate) fn filtered(
    segment: &Segment,
    fields: &Fields,
    filters: &Filters,
) -> tantivy::Result<Docs> {
    let mut docs = Docs::clone(&segment.readable);
    let ids = [
        (
            fields.page,
            filters
                .among
                .as_ref()
                .map(|pages| ids(pages, |page| page.0)),
        ),
        (fields.space, some_ids(&filters.spaces, |space| space.0)),
        (fields.author, some_ids(&filters.authors, |author| author.0)),
        (fields.tag, some_ids(&filters.tags, |tag| tag.0)),
    ];
    for (field, ids) in ids {
        if let Some(ids) = ids {
            docs.keep(&segment.with_any(field, &ids)?);
        }
    }
    let columns = &segment.columns;
    keep_within(&mut docs, segment, &filters.edited, |doc| {
        columns.edited(doc)
    });
    keep_within(&mut docs, segment, &filters.created, |doc| {
        columns.created(doc)
    });
    Ok(docs)
}

fn ids<T: Copy>(of: &[T], id: impl Fn(T) -> Uuid) -> Vec<Uuid> {
    of.iter().map(|one| id(*one)).collect()
}

fn some_ids<T: Copy>(of: &[T], id: impl Fn(T) -> Uuid) -> Option<Vec<Uuid>> {
    (!of.is_empty()).then(|| ids(of, id))
}

fn keep_within(
    docs: &mut Docs,
    segment: &Segment,
    ranges: &[Range<Moment>],
    time: impl Fn(DocId) -> Moment,
) {
    if ranges.is_empty() {
        return;
    }
    let mut kept = segment.no_docs();
    let is_within = |doc: &DocId| ranges.iter().any(|range| range.contains(&time(*doc)));
    docs.iter()
        .filter(is_within)
        .for_each(|doc| kept.insert(doc));
    *docs = kept;
}
