//! One change to several pages: all of them, or none.
//!
//! Whoever names a page twice means it once, and what is below another page that is named goes along with that one.

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::body::left_out;
use crate::lists::a_few;
use crate::tags::some_tags;
use crate::{
    AccessChangeConsent, ListEnd, MovePage, OldPlace, PageId, PageMove, PageNode, PageRestore,
    PageTitle, PlaceNow, PlaceWas, ReadersChange, SpaceId, TagName, TrashedPage, WrongField,
};

/// The pages that one request is about, each of them once, in the order in which they were first named: 1 to 100. The
/// database takes this and nothing else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeveralPages(Vec<PageId>);

impl SeveralPages {
    /// How many pages one request names.
    pub const MAX: usize = 100;

    #[must_use]
    pub fn as_slice(&self) -> &[PageId] {
        &self.0
    }

    /// The page, if it is only one.
    #[must_use]
    pub fn only(&self) -> Option<PageId> {
        match self.0.as_slice() {
            [page] => Some(*page),
            _ => None,
        }
    }
}

impl TryFrom<Vec<PageId>> for SeveralPages {
    type Error = WrongField;

    fn try_from(named: Vec<PageId>) -> Result<Self, WrongField> {
        if !(1..=Self::MAX).contains(&named.len()) {
            return Err(WrongField {
                field: "page_ids",
                message: "name 1 to 100 pages at a time",
            });
        }
        let mut pages: Vec<PageId> = Vec::with_capacity(named.len());
        for page in named {
            if !pages.contains(&page) {
                pages.push(page);
            }
        }
        Ok(Self(pages))
    }
}

impl From<PageId> for SeveralPages {
    fn from(page: PageId) -> Self {
        Self(vec![page])
    }
}

fn some_pages<'de, D: Deserializer<'de>>(json: D) -> Result<Vec<PageId>, D::Error> {
    a_few(json, 1..=SeveralPages::MAX, "pages at a time")
}

/// Pages to put in the trash together: all of them, or none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct TrashPages {
    /// 1 to 100. One that is below another one of them goes along with that, and comes back with it.
    #[serde(deserialize_with = "some_pages")]
    pub page_ids: Vec<PageId>,
}

impl TryFrom<TrashPages> for SeveralPages {
    type Error = WrongField;

    fn try_from(said: TrashPages) -> Result<Self, WrongField> {
        let TrashPages { page_ids } = said;
        page_ids.try_into()
    }
}

/// Pages that were just put in the trash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct TrashedPages {
    /// Those that are in the trash by themselves now, in the order in which they were named, each as `list_trashed_pages`
    /// has it.
    pub pages: Vec<TrashedPage>,
    /// Those that are below another one that was named. They went along with that, and come back with it.
    pub went_along: Vec<PageId>,
}

/// Where several pages go together, also out of the trash. The place is said as in [`MovePage`]: with `parent_page_id` or
/// `space_id`, or with `before_page_id` or `after_page_id`. They stand there in the order in which they are named.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct MovePages {
    /// 1 to 100. One that is below another one of them goes along with that and stays in it.
    #[serde(deserialize_with = "some_pages")]
    pub page_ids: Vec<PageId>,
    /// The page to put them in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub parent_page_id: Option<PageId>,
    /// The space to put them in, at the top.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub space_id: Option<SpaceId>,
    /// The page to put them directly before, in whatever that one is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub before_page_id: Option<PageId>,
    /// The page to put them directly after, in whatever that one is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub after_page_id: Option<PageId>,
    /// Where in the page or the space. Left out, it is `last`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub position: Option<ListEnd>,
    /// `ask` refuses another place where other people can see one of the pages. Left out, it is `accept`.
    #[serde(default, deserialize_with = "left_out")]
    pub access_change: AccessChangeConsent,
}

impl MovePages {
    /// The pages, and what is said about their place as it is said about that of one.
    fn parts(self) -> Result<(SeveralPages, MovePage), WrongField> {
        let Self {
            page_ids,
            parent_page_id,
            space_id,
            before_page_id,
            after_page_id,
            position,
            access_change,
        } = self;
        let pages = SeveralPages::try_from(page_ids)?;
        let moves =
            |beside: Option<PageId>| beside.is_some_and(|it| pages.as_slice().contains(&it));
        let message = "this page is one of `page_ids`, so nothing can go beside it: name one that stays where it is";
        for (field, beside) in [
            ("before_page_id", before_page_id),
            ("after_page_id", after_page_id),
        ] {
            if moves(beside) {
                return Err(WrongField { field, message });
            }
        }
        let place = MovePage {
            parent_page_id,
            space_id,
            before_page_id,
            after_page_id,
            position,
            access_change,
        };
        Ok((pages, place))
    }

    fn of(pages: &SeveralPages, place: MovePage) -> Self {
        let MovePage {
            parent_page_id,
            space_id,
            before_page_id,
            after_page_id,
            position,
            access_change,
        } = place;
        Self {
            page_ids: pages.as_slice().to_vec(),
            parent_page_id,
            space_id,
            before_page_id,
            after_page_id,
            position,
            access_change,
        }
    }
}

/// Several pages go to one place, one behind the other. See [`MovePages`], which is how a request says it. None of them
/// is the page beside which they go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PagesMove {
    pages: SeveralPages,
    to: PageMove,
}

impl PagesMove {
    #[must_use]
    pub fn pages(&self) -> &SeveralPages {
        &self.pages
    }

    #[must_use]
    pub fn to(&self) -> &PageMove {
        &self.to
    }
}

impl TryFrom<MovePages> for PagesMove {
    type Error = WrongField;

    fn try_from(said: MovePages) -> Result<Self, WrongField> {
        let (pages, place) = said.parts()?;
        let to = place.try_into()?;
        Ok(Self { pages, to })
    }
}

impl From<PagesMove> for MovePages {
    fn from(PagesMove { pages, to }: PagesMove) -> Self {
        Self::of(&pages, to.into())
    }
}

/// Several pages leave the trash. A request says it with [`MovePages`] too, or with their ids alone: each goes back to
/// where it was then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PagesRestore {
    pages: SeveralPages,
    to: PageRestore,
}

impl PagesRestore {
    #[must_use]
    pub fn pages(&self) -> &SeveralPages {
        &self.pages
    }

    #[must_use]
    pub fn to(&self) -> &PageRestore {
        &self.to
    }
}

impl TryFrom<MovePages> for PagesRestore {
    type Error = WrongField;

    fn try_from(said: MovePages) -> Result<Self, WrongField> {
        let (pages, place) = said.parts()?;
        let to = place.try_into()?;
        Ok(Self { pages, to })
    }
}

impl From<PagesRestore> for MovePages {
    fn from(PagesRestore { pages, to }: PagesRestore) -> Self {
        Self::of(&pages, to.into())
    }
}

/// Pages that stood one behind the other in the same place before a change. These fields are what `move_pages` takes: sent
/// to it as they are, they put the pages back there, in the order that they had.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PagesWere {
    /// In the order in which they stood.
    pub page_ids: Vec<PageId>,
    /// The page that they were in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub parent_page_id: Option<PageId>,
    /// The space, if they were at the top of that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub space_id: Option<SpaceId>,
    /// The page that they stood after, of those that you can see and that did not go too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub after_page_id: Option<PageId>,
    /// `first`, if they stood after none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub position: Option<ListEnd>,
}

impl PagesWere {
    /// `pages` stood at `place`, one behind the other in this order.
    #[must_use]
    pub fn new(pages: Vec<PageId>, place: OldPlace) -> Self {
        let PlaceWas {
            parent_page_id,
            space_id,
            after_page_id,
            position,
        } = place.into();
        Self {
            page_ids: pages,
            parent_page_id,
            space_id,
            after_page_id,
            position,
        }
    }
}

/// One of the pages of a change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PlacedPage {
    pub id: PageId,
    pub title: PageTitle,
}

/// Where pages are after a change, once for all that are in the same page or at the top of the same space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PagesNow {
    /// The page that they are in. `null` at the top of a space, and if they are `detached`.
    pub parent_page_id: Option<PageId>,
    /// The space, if they are at the top of one. This and `parent_page_id` say the place as `move_pages` takes it.
    pub space_id: Option<SpaceId>,
    /// The space that they are in, at the top or further down. `null` if you cannot open the space.
    pub in_space_id: Option<SpaceId>,
    /// Whether they are in a page that you cannot open.
    pub detached: bool,
    /// In the order in which they were named. After a move they stand in this order.
    pub pages: Vec<PlacedPage>,
}

impl PagesNow {
    /// Pages with the same place are together, and the places are in the order in which `pages` have them first.
    fn grouped(pages: Vec<PageNode>) -> Vec<Self> {
        let mut places: Vec<(PlaceNow, Vec<PlacedPage>)> = Vec::new();
        for node in pages {
            let place = PlaceNow::new(node.placement(), node.in_space_id);
            let page = PlacedPage {
                id: node.id,
                title: node.title,
            };
            match places.iter_mut().find(|(there, _)| *there == place) {
                Some((_, pages)) => pages.push(page),
                None => places.push((place, vec![page])),
            }
        }
        let places = places.into_iter().map(|(place, pages)| Self {
            parent_page_id: place.parent_page_id(),
            space_id: place.space_id(),
            in_space_id: place.in_space_id(),
            detached: place.is_detached(),
            pages,
        });
        places.collect()
    }
}

/// Pages that are read by the same people before a change, and by the same people after it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ReadersOfPages {
    pub page_ids: Vec<PageId>,
    pub change: ReadersChange,
}

/// Several pages in the place where they were just put.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct MovedPages {
    /// Those that were put somewhere, and where they are now. After a move that is one place.
    pub now: Vec<PagesNow>,
    /// Those that are below another one that was named. They went along with that and are still in it.
    pub went_along: Vec<PageId>,
    /// Who reads them now and who did before, once for all pages where that is the same. Only the pages are there that take
    /// their access from another place now. It says nothing about pages below that have lists of their own.
    pub readers: Vec<ReadersOfPages>,
    /// Where they were before, once for all that stood together. To undo it, send each of these to `move_pages` as it is, in
    /// any order. A page that was in something that you cannot see, or in a page that is still in the trash, is in none of
    /// them, and there are none for pages that came out of the trash to where they had been.
    pub was: Vec<PagesWere>,
}

impl MovedPages {
    /// `pages`: those that were put somewhere, as they are now, in the order in which they were named.
    #[must_use]
    pub fn new(
        pages: Vec<PageNode>,
        went_along: Vec<PageId>,
        readers: Vec<ReadersOfPages>,
        was: Vec<PagesWere>,
    ) -> Self {
        Self {
            now: PagesNow::grouped(pages),
            went_along,
            readers,
            was,
        }
    }
}

/// Tags to put on pages and to take off them, by name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct TagPages {
    /// 1 to 100.
    #[serde(deserialize_with = "some_pages")]
    pub page_ids: Vec<PageId>,
    /// The names of tags that all of the pages have then. A tag that is not there yet is made.
    #[serde(default, deserialize_with = "some_tags")]
    pub add: Vec<TagName>,
    /// The names of tags that none of the pages has then.
    #[serde(default, deserialize_with = "some_tags")]
    pub remove: Vec<TagName>,
}

/// A change of the tags of several pages. See [`TagPages`], which is how a request says it. It names one tag or more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PagesTagging {
    pages: SeveralPages,
    add: Vec<TagName>,
    remove: Vec<TagName>,
}

impl PagesTagging {
    #[must_use]
    pub fn pages(&self) -> &SeveralPages {
        &self.pages
    }

    #[must_use]
    pub fn add(&self) -> &[TagName] {
        &self.add
    }

    #[must_use]
    pub fn remove(&self) -> &[TagName] {
        &self.remove
    }
}

impl TryFrom<TagPages> for PagesTagging {
    type Error = WrongField;

    fn try_from(said: TagPages) -> Result<Self, WrongField> {
        let TagPages {
            page_ids,
            add,
            remove,
        } = said;
        if add.is_empty() && remove.is_empty() {
            return Err(WrongField {
                field: "add",
                message: "say which tags: their names go in `add`, in `remove` or in both",
            });
        }
        Ok(Self {
            pages: page_ids.try_into()?,
            add,
            remove,
        })
    }
}

/// The tags of a page after a change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct TagsOfPage {
    pub id: PageId,
    /// The names of all its tags now.
    pub tags: Vec<TagName>,
    /// The names of all that it had before. Only there if they are others now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub was: Option<Vec<TagName>>,
}

/// Pages with the tags that they have now, in the order in which they were named.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct TaggedPages {
    pub pages: Vec<TagsOfPage>,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    TrashPages::export_all(config)?;
    TrashedPages::export_all(config)?;
    MovePages::export_all(config)?;
    MovedPages::export_all(config)?;
    TagPages::export_all(config)?;
    TaggedPages::export_all(config)
}

#[cfg(test)]
#[path = "several_tests.rs"]
mod tests;
