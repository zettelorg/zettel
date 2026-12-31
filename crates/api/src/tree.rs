//! Where pages are. The tree is sent as a flat list, and a reader gets only the pages they may see.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::parts::wire_list;
use crate::{PageId, SpaceId};

/// What a page is put in: the top of a space, or another page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "in", rename_all = "snake_case")]
pub enum ParentRef {
    Space { space_id: SpaceId },
    Page { page_id: PageId },
}

/// Where a page goes among its siblings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "to", rename_all = "snake_case")]
pub enum PageOrder {
    First,
    #[default]
    Last,
    Before {
        page_id: PageId,
    },
    After {
        page_id: PageId,
    },
}

/// Where a page is, as far as its reader may know. An answer says it with the fields of [`PlaceNow`], and an export as it is
/// here (`docs/export.md`), so its words stay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "at", rename_all = "snake_case")]
pub enum Placement {
    /// At the top of its space.
    Root,
    Child {
        parent_id: PageId,
    },
    /// Below a page the reader may not see, whose id is not sent.
    Detached,
}

/// The fields of an answer that say where a page is. `parent_page_id` and `space_id` mean what they mean in a request that
/// puts a page somewhere, so what an answer says can be sent to `move_pages` as it is. At most one of the two is there. The
/// space that a page is in, however deep, has a name of its own, `in_space_id`: a request has no such field.
///
/// Every answer about a page has these fields as its own. [`PlaceNow::new`] is the one place that says what is in them, and
/// [`with_place!`](crate::with_place) the one that puts them there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaceNow {
    parent_page_id: Option<PageId>,
    space_id: Option<SpaceId>,
    in_space_id: Option<SpaceId>,
    detached: bool,
}

impl PlaceNow {
    /// `space`: the one that the page is in, if its reader can open that.
    #[must_use]
    pub const fn new(placement: Placement, space: Option<SpaceId>) -> Self {
        let (parent_page_id, space_id, detached) = match placement {
            Placement::Root => (None, space, false),
            Placement::Child { parent_id } => (Some(parent_id), None, false),
            Placement::Detached => (None, None, true),
        };
        Self {
            parent_page_id,
            space_id,
            in_space_id: space,
            detached,
        }
    }

    /// The page that it is in.
    #[must_use]
    pub const fn parent_page_id(self) -> Option<PageId> {
        self.parent_page_id
    }

    /// The space, if it is at the top of one.
    #[must_use]
    pub const fn space_id(self) -> Option<SpaceId> {
        self.space_id
    }

    /// The space that it is in, however deep.
    #[must_use]
    pub const fn in_space_id(self) -> Option<SpaceId> {
        self.in_space_id
    }

    /// Whether it is in a page that its reader cannot open.
    #[must_use]
    pub const fn is_detached(self) -> bool {
        self.detached
    }
}

/// Makes a type that says where something is, of a [`PlaceNow`] and of what else the type has: all four fields together,
/// so that they never say two things.
#[macro_export]
macro_rules! with_place {
    ($place:expr; $name:ident { $($more:tt)* }) => {{
        let place: $crate::PlaceNow = $place;
        $name {
            parent_page_id: place.parent_page_id(),
            space_id: place.space_id(),
            in_space_id: place.in_space_id(),
            detached: place.is_detached(),
            $($more)*
        }
    }};
}

/// Declares a line that is a page: all that the tree says of it, as fields of its own, and then what only this type has.
/// There is one list of these fields, so that a page has the same ones in every answer.
macro_rules! page_line {
    ($(#[$about:meta])* pub struct $name:ident { $($more:tt)* }) => {
        $(#[$about])*
        #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
        pub struct $name {
            pub id: $crate::PageId,
            pub title: $crate::PageTitle,
            pub kind: $crate::PageKind,
            /// The page that it is in. `null` at the top of a space, and if it is `detached`.
            pub parent_page_id: Option<$crate::PageId>,
            /// The space, if the page is at the top of one, and `null` if it is in another page: `in_space_id` says the space
            /// in any case. This one and `parent_page_id` say a place as `move_pages` takes it.
            pub space_id: Option<$crate::SpaceId>,
            /// The space that the page is in, at the top or further down. `null` if you cannot open the space.
            pub in_space_id: Option<$crate::SpaceId>,
            /// Whether it is in a page that you cannot open. Nothing says then which one that is.
            pub detached: bool,
            /// Compared as text, it says the order of the pages that are in the same page or at the top of the same space.
            /// `null` if you cannot open what the page is in, because it hints at pages there that you cannot see either.
            pub sort_key: Option<$crate::Position>,
            /// What else the page is called. Whoever can read the title can read these.
            pub other_names: Vec<$crate::OtherName>,
            pub icon: Option<$crate::Icon>,
            /// What you may do with the page.
            pub level: $crate::AccessLevel,
            /// When the title or the text was last edited. Moving or sharing the page does not change it.
            pub updated_at: $crate::Timestamp,
            /// Who did that. `null` if nobody knows, or that account is gone.
            pub edited_by: Option<$crate::Editor>,
            /// Whether a public link shows it now, its own or that of a page above: then anybody who has the address reads it,
            /// without an account.
            pub is_public: bool,
            $($more)*
        }

        impl $name {
            /// Where the page is.
            #[must_use]
            pub const fn placement(&self) -> $crate::Placement {
                match self.parent_page_id {
                    Some(parent_id) => $crate::Placement::Child { parent_id },
                    None if self.detached => $crate::Placement::Detached,
                    None => $crate::Placement::Root,
                }
            }
        }
    };
}
pub(crate) use page_line;

/// Makes one of the types that [`page_line`] declares of another one, and of what only the new one has.
macro_rules! as_page_line {
    ($from:ident { $($left:tt)* } = $page:expr; $name:ident { $($more:tt)* }) => {{
        let $from {
            id,
            title,
            kind,
            parent_page_id,
            space_id,
            in_space_id,
            detached,
            sort_key,
            other_names,
            icon,
            level,
            updated_at,
            edited_by,
            is_public,
            $($left)*
        } = $page;
        $name {
            id,
            title,
            kind,
            parent_page_id,
            space_id,
            in_space_id,
            detached,
            sort_key,
            other_names,
            icon,
            level,
            updated_at,
            edited_by,
            is_public,
            $($more)*
        }
    }};
}
pub(crate) use as_page_line;

page_line! {
    /// A page as the tree shows it.
    pub struct PageNode {}
}

wire_list! {
    /// The pages that were asked for by id, without those that the reader cannot open.
    PageNodeList of PageNode, whole
}

wire_list! {
    /// The pages of the tree, by id, without those in the trash and without the rows of the databases that
    /// the reader can open: a row is asked for by its id, or with the rows of its database. A page below a row is here,
    /// and names that row as what it is in.
    TreePage of PageNode, after PageId, at most 5000
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    PageNodeList::export_all(config)?;
    ParentRef::export_all(config)?;
    PageOrder::export_all(config)?;
    TreePage::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{MovePage, NewPlace, PageMove, UserId};

    #[test]
    fn a_page_below_a_hidden_one_has_no_place_among_others() {
        let node = json!({
            "id": PageId::generate(),
            "kind": "page",
            "parent_page_id": null,
            "space_id": null,
            "in_space_id": null,
            "detached": true,
            "sort_key": null,
            "title": "Notes",
            "other_names": ["Scraps"],
            "icon": null,
            "level": "view",
            "updated_at": "2026-12-25T15:00:00.000000Z",
            "edited_by": {
                "person": { "user_id": UserId::generate(), "display_name": "Ana" },
                "through": { "kind": "mcp", "token": null },
            },
            "is_public": false,
        });
        let read: PageNode = serde_json::from_value(node.clone()).unwrap();
        assert_eq!(
            (read.placement(), &read.sort_key),
            (Placement::Detached, &None)
        );
        assert_eq!(serde_json::to_value(read).unwrap(), node);
    }

    /// Whatever an answer says of a place, a move that is sent these two fields puts something there, and one that is sent
    /// nothing is refused: nobody can say where a page is that they cannot see.
    #[test]
    fn what_an_answer_says_of_a_place_is_what_a_move_takes() {
        let (parent_id, space_id) = (PageId::generate(), SpaceId::generate());
        let (page, space) = (
            ParentRef::Page { page_id: parent_id },
            ParentRef::Space { space_id },
        );
        for (placement, seen, place) in [
            (Placement::Root, Some(space_id), Some(space)),
            (Placement::Root, None, None),
            (Placement::Child { parent_id }, Some(space_id), Some(page)),
            (Placement::Child { parent_id }, None, Some(page)),
            (Placement::Detached, Some(space_id), None),
            (Placement::Detached, None, None),
        ] {
            let now = PlaceNow::new(placement, seen);
            assert_eq!(now.in_space_id(), seen);
            assert_eq!(now.is_detached(), placement == Placement::Detached);
            let sent =
                json!({ "parent_page_id": now.parent_page_id(), "space_id": now.space_id() });
            let sent: MovePage = serde_json::from_value(sent).unwrap();
            let read = PageMove::try_from(sent).ok().map(|to| to.place);
            assert_eq!(read, place.map(NewPlace::last_in), "{placement:?}");
        }
    }
}
