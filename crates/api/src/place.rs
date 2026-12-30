//! Where a page goes: what a request says about it, in plain fields, and the one place that this means.
//!
//! Every body that puts a page somewhere has the same five fields: [`NewPage`](crate::NewPage) and [`MovePage`], which is
//! also what a page is taken out of the trash with. [`SaidPlace`] is what they say together, and [`SaidPlace::read`] is the only reading of it, so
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

impl Side {
    /// What a request says that page with.
    #[must_use]
    pub const fn field(self) -> &'static str {
        match self {
            Self::Before => "before_page_id",
            Self::After => "after_page_id",
        }
    }
}

/// The one place where a page goes. The database takes this and nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewPlace {
    /// In a page or at the top of a space.
    In { parent: ParentRef, end: ListEnd },
    /// Directly beside another page, in whatever that one is in when the page gets there.
    NextTo {
        page_id: PageId,
        side: Side,
        /// What that one has to be in then, if anybody has said it. If it is somewhere else by now, the page goes
        /// nowhere: whoever has agreed to a place has not agreed to another one.
        within: Option<ParentRef>,
    },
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
        Self::NextTo {
            page_id,
            side: Side::Before,
            within: None,
        }
    }

    #[must_use]
    pub const fn after(page_id: PageId) -> Self {
        Self::NextTo {
            page_id,
            side: Side::After,
            within: None,
        }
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
    /// If two of them say different places, or `position` stands where it means nothing.
    pub fn read(self) -> Result<Option<NewPlace>, WrongField> {
        let within = match (self.parent_page_id, self.space_id) {
            (Some(_), Some(_)) => {
                return Err(WrongField {
                    field: "space_id",
                    message: "say only one of `parent_page_id` and `space_id`: `space_id` is for the top of a space",
                });
            }
            (Some(page_id), None) => Some(ParentRef::Page { page_id }),
            (None, Some(space_id)) => Some(ParentRef::Space { space_id }),
            (None, None) => None,
        };
        let beside = match (self.before_page_id, self.after_page_id) {
            (Some(_), Some(_)) => {
                return Err(WrongField {
                    field: "after_page_id",
                    message: "say only one of `before_page_id` and `after_page_id`: each of them says the exact place",
                });
            }
            (Some(page_id), None) => Some((page_id, Side::Before)),
            (None, Some(page_id)) => Some((page_id, Side::After)),
            (None, None) => None,
        };
        match (within, beside, self.position) {
            (_, Some(_), Some(_)) => Err(WrongField {
                field: "position",
                message: "leave out `position`: `before_page_id` and `after_page_id` say the exact place",
            }),
            (within, Some((page_id, side)), None) => Ok(Some(NewPlace::NextTo {
                page_id,
                side,
                within,
            })),
            (Some(parent), None, position) => Ok(Some(NewPlace::In {
                parent,
                end: position.unwrap_or_default(),
            })),
            (None, None, Some(_)) => Err(WrongField {
                field: "position",
                message: "`position` is a place in a page or a space: say also which one, with `parent_page_id` or \
                          `space_id`",
            }),
            (None, None, None) => Ok(None),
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

    /// What says that a page is in this.
    fn within(parent: ParentRef) -> Self {
        match parent {
            ParentRef::Page { page_id } => Self {
                parent_page_id: Some(page_id),
                ..Self::default()
            },
            ParentRef::Space { space_id } => Self {
                space_id: Some(space_id),
                ..Self::default()
            },
        }
    }
}

/// How a program of ours says it.
impl From<NewPlace> for SaidPlace {
    fn from(place: NewPlace) -> Self {
        match place {
            NewPlace::In { parent, end } => Self {
                position: Some(end),
                ..Self::within(parent)
            },
            NewPlace::NextTo {
                page_id,
                side,
                within,
            } => {
                let said = within.map_or_else(Self::default, Self::within);
                match side {
                    Side::Before => Self {
                        before_page_id: Some(page_id),
                        ..said
                    },
                    Side::After => Self {
                        after_page_id: Some(page_id),
                        ..said
                    },
                }
            }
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

/// Where a page goes, also out of the trash: to the page `parent_page_id`, to the top of the space `space_id`, or beside
/// the page `before_page_id` or `after_page_id`. With one of the last two, one of the first two says where that page has to
/// be, and the page goes nowhere if it is not there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema, TS)]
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
    /// `ask` refuses another place where other people can see the page. Left out, it is `accept`.
    #[serde(default, deserialize_with = "left_out")]
    pub access_change: AccessChangeConsent,
}

/// A page goes to another place. See [`MovePage`], which is how a request says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageMove {
    pub place: NewPlace,
    pub access_change: AccessChangeConsent,
}

impl MovePage {
    /// What it says about a place, and about who can see the page there.
    fn parts(self) -> (SaidPlace, AccessChangeConsent) {
        let Self {
            parent_page_id,
            space_id,
            before_page_id,
            after_page_id,
            position,
            access_change,
        } = self;
        let place = SaidPlace {
            parent_page_id,
            space_id,
            before_page_id,
            after_page_id,
            position,
        };
        (place, access_change)
    }
}

impl TryFrom<MovePage> for PageMove {
    type Error = WrongField;

    fn try_from(said: MovePage) -> Result<Self, WrongField> {
        let (place, access_change) = said.parts();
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

/// Where a page goes when it leaves the trash. A request says it with [`MovePage`] too, or with nothing in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageRestore {
    /// Back to where it was, with the access it had.
    Original,
    /// To another place, by the rules of a move.
    Into(PageMove),
}

impl TryFrom<MovePage> for PageRestore {
    type Error = WrongField;

    fn try_from(said: MovePage) -> Result<Self, WrongField> {
        let (place, access_change) = said.parts();
        Ok(match place.read()? {
            None => Self::Original,
            Some(place) => Self::Into(PageMove {
                place,
                access_change,
            }),
        })
    }
}

impl From<PageRestore> for MovePage {
    fn from(to: PageRestore) -> Self {
        match to {
            PageRestore::Original => Self::default(),
            PageRestore::Into(to) => to.into(),
        }
    }
}

/// Where a page was, as somebody who can see what it was in finds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OldPlace {
    pub parent: ParentRef,
    /// The page that stood before it, of those that they can see. `None`: it was the first of those.
    pub after: Option<PageId>,
}

/// Where a page was before it was moved. It is in the words of a move, so sent back as it is it puts the page there
/// again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PlaceWas {
    /// The page that it was in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub parent_page_id: Option<PageId>,
    /// The space that it was in, at the top.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub space_id: Option<SpaceId>,
    /// The page directly before it, of those that the caller can see.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub after_page_id: Option<PageId>,
    /// `first`, if there was none before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub position: Option<ListEnd>,
}

/// In the words of a request that puts a page there again.
impl From<OldPlace> for SaidPlace {
    fn from(OldPlace { parent, after }: OldPlace) -> Self {
        Self {
            after_page_id: after,
            position: after.is_none().then_some(ListEnd::First),
            ..Self::within(parent)
        }
    }
}

impl From<OldPlace> for PlaceWas {
    fn from(place: OldPlace) -> Self {
        let SaidPlace {
            parent_page_id,
            space_id,
            // Whoever says where a page was says what it stood after.
            before_page_id: _,
            after_page_id,
            position,
        } = place.into();
        Self {
            parent_page_id,
            space_id,
            after_page_id,
            position,
        }
    }
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    PlaceWas::export_all(config)?;
    MovePage::export_all(config)
}

#[cfg(test)]
#[path = "place_tests.rs"]
mod tests;
