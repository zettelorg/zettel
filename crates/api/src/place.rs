//! Where a page goes: what a request says about it, in plain fields, and the one place that this means.
//!
//! Every body that puts a page somewhere has the same five fields: [`NewPage`](crate::NewPage), [`MovePage`] and
//! [`RestorePage`]. [`SaidPlace`] is what they say together, and [`SaidPlace::read`] is the only reading of it, so
//! a combination that means nothing is refused in the same words everywhere.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::body::left_out;
use crate::{PageId, ParentRef, SpaceId, WrongField};

/// One end of a list.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(rename_all = "snake_case")]
pub enum ListEnd {
    First,
    #[default]
    Last,
}

/// Which side of another page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    Before,
    After,
}

/// The one place where a page goes. The database takes this and nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewPlace {
    /// In a page or at the top of a space.
    In { parent: ParentRef, end: ListEnd },
    /// Directly beside another page, in whatever that one is in when the page gets there.
    NextTo { page_id: PageId, side: Side },
}

impl NewPlace {
    #[must_use]
    pub const fn first_in(parent: ParentRef) -> Self {
        let end = ListEnd::First;
        Self::In { parent, end }
    }

    #[must_use]
    pub const fn last_in(parent: ParentRef) -> Self {
        let end = ListEnd::Last;
        Self::In { parent, end }
    }

    #[must_use]
    pub const fn before(page_id: PageId) -> Self {
        let side = Side::Before;
        Self::NextTo { page_id, side }
    }

    #[must_use]
    pub const fn after(page_id: PageId) -> Self {
        let side = Side::After;
        Self::NextTo { page_id, side }
    }
}

/// The fields of a request that say where a page goes, as they came.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SaidPlace {
    pub parent_page_id: Option<PageId>,
    pub space_id: Option<SpaceId>,
    pub before_page_id: Option<PageId>,
    pub after_page_id: Option<PageId>,
    pub position: Option<ListEnd>,
}

impl SaidPlace {
    /// The place that the fields mean. `None` if they say nothing at all.
    ///
    /// # Errors
    ///
    /// If more than one of them says where, or `position` stands where it means nothing.
    pub fn read(self) -> Result<Option<NewPlace>, WrongField> {
        let page = |page_id| NewPlace::last_in(ParentRef::Page { page_id });
        let space = |space_id| NewPlace::last_in(ParentRef::Space { space_id });
        let said = [
            ("parent_page_id", self.parent_page_id.map(page)),
            ("space_id", self.space_id.map(space)),
            ("before_page_id", self.before_page_id.map(NewPlace::before)),
            ("after_page_id", self.after_page_id.map(NewPlace::after)),
        ];
        let mut said = said
            .iter()
            .filter_map(|(field, place)| Some((*field, (*place)?)));
        match (said.next(), said.next(), self.position) {
            (Some(_), Some((field, _)), _) => Err(WrongField {
                field,
                message: "say only one of `parent_page_id`, `space_id`, `before_page_id` and `after_page_id`: each \
                          of them says by itself where the page goes",
            }),
            (Some((_, NewPlace::In { parent, .. })), None, position) => Ok(Some(NewPlace::In {
                parent,
                end: position.unwrap_or_default(),
            })),
            (Some((_, NewPlace::NextTo { .. })), None, Some(_)) => Err(WrongField {
                field: "position",
                message: "leave out `position`: `before_page_id` and `after_page_id` say the exact place",
            }),
            (Some((_, beside @ NewPlace::NextTo { .. })), None, None) => Ok(Some(beside)),
            (None, _, Some(_)) => Err(WrongField {
                field: "position",
                message: "`position` is a place in a page or a space: say also which one, with `parent_page_id` or \
                          `space_id`",
            }),
            (None, _, None) => Ok(None),
        }
    }

    /// The same for a request that has to say where.
    ///
    /// # Errors
    ///
    /// As for [`SaidPlace::read`], and if the fields say nothing.
    pub fn read_one(self) -> Result<NewPlace, WrongField> {
        self.read()?.ok_or(WrongField {
            field: "parent_page_id",
            message: "say where the page goes, with one of `parent_page_id`, `space_id`, `before_page_id` and \
                      `after_page_id`",
        })
    }
}

/// How a program of ours says it.
impl From<NewPlace> for SaidPlace {
    fn from(place: NewPlace) -> Self {
        let nothing = Self::default();
        match place {
            NewPlace::In { parent, end } => {
                let position = Some(end);
                match parent {
                    ParentRef::Page { page_id } => Self {
                        parent_page_id: Some(page_id),
                        position,
                        ..nothing
                    },
                    ParentRef::Space { space_id } => Self {
                        space_id: Some(space_id),
                        position,
                        ..nothing
                    },
                }
            }
            NewPlace::NextTo { page_id, side } => match side {
                Side::Before => Self {
                    before_page_id: Some(page_id),
                    ..nothing
                },
                Side::After => Self {
                    after_page_id: Some(page_id),
                    ..nothing
                },
            },
        }
    }
}

/// Whether the caller agrees that a move changes who can see the page. Without that it is `access_would_change`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(rename_all = "snake_case")]
pub enum AccessChangeConsent {
    Ask,
    #[default]
    Accept,
}

/// Where a page goes: exactly one of `parent_page_id`, `space_id`, `before_page_id` and `after_page_id` says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct MovePage {
    /// The page to put it in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub parent_page_id: Option<PageId>,
    /// The space to put it in, at the top.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub space_id: Option<SpaceId>,
    /// The page to put it directly before, in whatever that one is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub before_page_id: Option<PageId>,
    /// The page to put it directly after, in whatever that one is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub after_page_id: Option<PageId>,
    /// Where in the page or the space. Left out, it is `last`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub position: Option<ListEnd>,
    /// `ask` refuses a move after which other people can see the page. Left out, it is `accept`.
    #[serde(default, deserialize_with = "left_out")]
    pub access_change: AccessChangeConsent,
}

/// A page goes to another place. See [`MovePage`], which is how a request says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageMove {
    pub place: NewPlace,
    pub access_change: AccessChangeConsent,
}

impl TryFrom<MovePage> for PageMove {
    type Error = WrongField;

    fn try_from(said: MovePage) -> Result<Self, WrongField> {
        let MovePage {
            parent_page_id,
            space_id,
            before_page_id,
            after_page_id,
            position,
            access_change,
        } = said;
        let place = SaidPlace {
            parent_page_id,
            space_id,
            before_page_id,
            after_page_id,
            position,
        };
        Ok(Self {
            place: place.read_one()?,
            access_change,
        })
    }
}

impl From<PageMove> for MovePage {
    fn from(to: PageMove) -> Self {
        let place = SaidPlace::from(to.place);
        Self {
            parent_page_id: place.parent_page_id,
            space_id: place.space_id,
            before_page_id: place.before_page_id,
            after_page_id: place.after_page_id,
            position: place.position,
            access_change: to.access_change,
        }
    }
}

/// Where a page goes when it leaves the trash: back to where it was if nothing is said. Another place is said as for a
/// move, by exactly one of `parent_page_id`, `space_id`, `before_page_id` and `after_page_id`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema, TS)]
pub struct RestorePage {
    /// The page to put it in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub parent_page_id: Option<PageId>,
    /// The space to put it in, at the top.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub space_id: Option<SpaceId>,
    /// The page to put it directly before, in whatever that one is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub before_page_id: Option<PageId>,
    /// The page to put it directly after, in whatever that one is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub after_page_id: Option<PageId>,
    /// Where in the page or the space. Left out, it is `last`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub position: Option<ListEnd>,
    /// `ask` refuses another place where other people can see the page. Left out, it is `accept`.
    #[serde(default, deserialize_with = "left_out")]
    pub access_change: AccessChangeConsent,
}

/// Where a page goes when it leaves the trash. See [`RestorePage`], which is how a request says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageRestore {
    /// Back to where it was, with the access it had.
    Original,
    /// To another place, by the rules of a move.
    Into(PageMove),
}

impl TryFrom<RestorePage> for PageRestore {
    type Error = WrongField;

    fn try_from(said: RestorePage) -> Result<Self, WrongField> {
        let RestorePage {
            parent_page_id,
            space_id,
            before_page_id,
            after_page_id,
            position,
            access_change,
        } = said;
        let place = SaidPlace {
            parent_page_id,
            space_id,
            before_page_id,
            after_page_id,
            position,
        };
        Ok(match place.read()? {
            None => Self::Original,
            Some(place) => Self::Into(PageMove {
                place,
                access_change,
            }),
        })
    }
}

impl From<PageRestore> for RestorePage {
    fn from(to: PageRestore) -> Self {
        match to {
            PageRestore::Original => Self::default(),
            PageRestore::Into(PageMove {
                place,
                access_change,
            }) => {
                let place = SaidPlace::from(place);
                Self {
                    parent_page_id: place.parent_page_id,
                    space_id: place.space_id,
                    before_page_id: place.before_page_id,
                    after_page_id: place.after_page_id,
                    position: place.position,
                    access_change,
                }
            }
        }
    }
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    MovePage::export_all(config)?;
    RestorePage::export_all(config)
}

#[cfg(test)]
#[path = "place_tests.rs"]
mod tests;
