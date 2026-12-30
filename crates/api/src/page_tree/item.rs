//! One line of the tree. On the wire it is flat, so that a program reads every item in the same way. Only
//! [`TreeItem::new`] makes one, from a [`TreeThing`], which cannot say what cannot be: a space that is below something, or
//! a page that is detached and says what it is below.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use super::SubpageCount;
use crate::newtypes::wire_id;
use crate::{Icon, PageId, PageKind, PageTitle, PlaceNow, Placement, SpaceId};

wire_id! {
    /// What an item of the tree has as its `id`: that of a page, or of a space if the item is one.
    TreeItemId
}

impl From<SpaceId> for TreeItemId {
    fn from(SpaceId(id): SpaceId) -> Self {
        Self(id)
    }
}

impl From<PageId> for TreeItemId {
    fn from(PageId(id): PageId) -> Self {
        Self(id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum TreeItemKind {
    Space,
    Page,
    /// A page whose subpages are its rows.
    Database,
}

impl From<PageKind> for TreeItemKind {
    fn from(kind: PageKind) -> Self {
        match kind {
            PageKind::Page => Self::Page,
            PageKind::Database => Self::Database,
        }
    }
}

/// Where a page is, as far as its reader may know.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageSpot {
    /// At the top of a space.
    Top { space_id: SpaceId, depth: u8 },
    Below {
        parent_page_id: PageId,
        /// `None` if the reader can open the page above, and not the space.
        space_id: Option<SpaceId>,
        depth: u8,
    },
    /// In something that the reader cannot open. It is always on the first level.
    Detached {
        /// `None` if that is the space.
        space_id: Option<SpaceId>,
    },
}

/// What an item is, and where.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeThing {
    /// Always on the first level.
    Space(SpaceId),
    Page {
        id: PageId,
        kind: PageKind,
        spot: PageSpot,
    },
}

/// One line of the tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(try_from = "SentItem")]
pub struct TreeItem {
    kind: TreeItemKind,
    id: TreeItemId,
    /// The title of a page, or the name of a space.
    title: PageTitle,
    icon: Option<Icon>,
    /// 0 for the first level, and one more for whatever is below.
    depth: u8,
    /// How many pages are directly below, whether they are shown or not. For a database that is its rows: they are shown
    /// only to whoever asks for the database itself.
    subpages: SubpageCount,
    /// Whether it is in a page that you cannot open. It is on the first level then.
    detached: bool,
    /// The page that it is in. `null` for a space, for a page at the top of one, and if it is `detached`.
    parent_page_id: Option<PageId>,
    /// The space, if this is a page at the top of one. This and `parent_page_id` say the place as `move_pages` takes it.
    space_id: Option<SpaceId>,
    /// The space that a page is in, at the top or further down. `null` if you cannot open the space, and for a space.
    in_space_id: Option<SpaceId>,
}

impl PageSpot {
    fn place(self) -> PlaceNow {
        match self {
            Self::Top { space_id, .. } => PlaceNow::new(Placement::Root, Some(space_id)),
            Self::Below {
                parent_page_id: parent_id,
                space_id,
                ..
            } => PlaceNow::new(Placement::Child { parent_id }, space_id),
            Self::Detached { space_id } => PlaceNow::new(Placement::Detached, space_id),
        }
    }

    fn depth(self) -> u8 {
        match self {
            Self::Top { depth, .. } | Self::Below { depth, .. } => depth,
            Self::Detached { .. } => 0,
        }
    }
}

impl TreeItem {
    #[must_use]
    pub fn new(
        thing: TreeThing,
        title: PageTitle,
        icon: Option<Icon>,
        subpages: SubpageCount,
    ) -> Self {
        let (kind, id, depth, place) = match thing {
            TreeThing::Space(id) => (TreeItemKind::Space, id.into(), 0, None),
            TreeThing::Page { id, kind, spot } => {
                (kind.into(), id.into(), spot.depth(), Some(spot.place()))
            }
        };
        Self {
            kind,
            id,
            title,
            icon,
            depth,
            subpages,
            detached: place.is_some_and(PlaceNow::is_detached),
            parent_page_id: place.and_then(PlaceNow::parent_page_id),
            space_id: place.and_then(PlaceNow::space_id),
            in_space_id: place.and_then(PlaceNow::in_space_id),
        }
    }

    #[must_use]
    pub fn kind(&self) -> TreeItemKind {
        self.kind
    }

    #[must_use]
    pub fn id(&self) -> TreeItemId {
        self.id
    }

    #[must_use]
    pub fn title(&self) -> &str {
        self.title.as_str()
    }

    #[must_use]
    pub fn depth(&self) -> u8 {
        self.depth
    }

    #[must_use]
    pub fn subpages(&self) -> SubpageCount {
        self.subpages
    }

    /// Whether it is a page in something that its reader cannot open.
    #[must_use]
    pub fn is_detached(&self) -> bool {
        self.detached
    }

    #[must_use]
    pub fn parent_page_id(&self) -> Option<PageId> {
        self.parent_page_id
    }

    /// The space that a page is in. `None` for a space, and if the reader cannot open it.
    #[must_use]
    pub fn in_space_id(&self) -> Option<SpaceId> {
        self.in_space_id
    }

    /// Where a page is that is directly in this one.
    #[must_use]
    pub fn inside(&self) -> PageSpot {
        let depth = self.depth.saturating_add(1);
        match self.kind {
            TreeItemKind::Space => PageSpot::Top {
                space_id: SpaceId(self.id.0),
                depth,
            },
            TreeItemKind::Page | TreeItemKind::Database => PageSpot::Below {
                parent_page_id: PageId(self.id.0),
                space_id: self.in_space_id,
                depth,
            },
        }
    }
}

/// An item as it is sent, before anybody has looked whether there can be such a one.
#[derive(Deserialize)]
struct SentItem {
    kind: TreeItemKind,
    id: TreeItemId,
    title: PageTitle,
    icon: Option<Icon>,
    depth: u8,
    subpages: SubpageCount,
    detached: bool,
    parent_page_id: Option<PageId>,
    space_id: Option<SpaceId>,
    in_space_id: Option<SpaceId>,
}

/// For an item that no server sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("an item of the tree cannot be there and like that")]
pub struct TreeItemError;

impl TryFrom<SentItem> for TreeItem {
    type Error = TreeItemError;

    fn try_from(sent: SentItem) -> Result<Self, TreeItemError> {
        let (depth, space_id) = (sent.depth, sent.in_space_id);
        let page = |kind| {
            let spot = match (sent.detached, sent.parent_page_id, space_id) {
                (true, _, _) => PageSpot::Detached { space_id },
                (false, Some(parent_page_id), _) => PageSpot::Below {
                    parent_page_id,
                    space_id,
                    depth,
                },
                (false, None, Some(space_id)) => PageSpot::Top { space_id, depth },
                (false, None, None) => return Err(TreeItemError),
            };
            let id = PageId(sent.id.0);
            Ok(TreeThing::Page { id, kind, spot })
        };
        let thing = match sent.kind {
            TreeItemKind::Space => TreeThing::Space(SpaceId(sent.id.0)),
            TreeItemKind::Page => page(PageKind::Page)?,
            TreeItemKind::Database => page(PageKind::Database)?,
        };
        let item = Self::new(thing, sent.title, sent.icon, sent.subpages);
        // What the item cannot say was not true.
        let is_as_sent = (
            item.depth,
            item.detached,
            item.parent_page_id,
            item.space_id,
            item.in_space_id,
        ) == (
            depth,
            sent.detached,
            sent.parent_page_id,
            sent.space_id,
            space_id,
        );
        is_as_sent.then_some(item).ok_or(TreeItemError)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn read(item: &Value) -> Result<TreeItem, serde_json::Error> {
        serde_json::from_value(item.clone())
    }

    #[test]
    fn every_item_has_the_same_fields() {
        let (space, page) = (SpaceId::generate(), PageId::generate());
        let count = |count: u16| SubpageCount::try_from(count).unwrap();
        let in_page = PageId::generate();
        let of = |kind, spot| TreeThing::Page {
            id: page,
            kind,
            spot,
        };
        let below = PageSpot::Below {
            parent_page_id: in_page,
            space_id: Some(space),
            depth: 2,
        };
        let apart = PageSpot::Detached { space_id: None };
        for (thing, sent) in [
            (
                TreeThing::Space(space),
                json!({ "kind": "space", "id": space, "title": "Name", "icon": null, "depth": 0, "subpages": 7,
                        "detached": false, "parent_page_id": null, "space_id": null, "in_space_id": null }),
            ),
            (
                of(
                    PageKind::Page,
                    PageSpot::Top {
                        space_id: space,
                        depth: 1,
                    },
                ),
                json!({ "kind": "page", "id": page, "title": "Name", "icon": null, "depth": 1, "subpages": 7,
                        "detached": false, "parent_page_id": null, "space_id": space, "in_space_id": space }),
            ),
            (
                of(PageKind::Page, below),
                json!({ "kind": "page", "id": page, "title": "Name", "icon": null, "depth": 2, "subpages": 7,
                        "detached": false, "parent_page_id": in_page, "space_id": null, "in_space_id": space }),
            ),
            (
                of(PageKind::Database, apart),
                json!({ "kind": "database", "id": page, "title": "Name", "icon": null, "depth": 0, "subpages": 7,
                        "detached": true, "parent_page_id": null, "space_id": null, "in_space_id": null }),
            ),
        ] {
            let title = PageTitle::nearest("Name");
            let item = TreeItem::new(thing, title, None, count(7));
            assert_eq!(serde_json::to_value(&item).unwrap(), sent);
            assert_eq!(read(&sent).unwrap(), item);
        }
    }

    #[test]
    fn what_cannot_be_is_not_read() {
        let (space, page) = (SpaceId::generate(), PageId::generate());
        let good = json!({ "kind": "page", "id": page, "title": "", "icon": null, "depth": 1, "subpages": 0,
                           "detached": false, "parent_page_id": null, "space_id": space, "in_space_id": space });
        assert!(read(&good).is_ok());
        for changes in [
            json!({ "kind": "space" }),
            json!({ "kind": "space", "depth": 0, "detached": true }),
            json!({ "kind": "space", "depth": 0, "id": space, "parent_page_id": page }),
            json!({ "detached": true }),
            json!({ "detached": true, "depth": 0, "parent_page_id": page }),
            json!({ "space_id": null }),
            json!({ "in_space_id": null }),
            json!({ "space_id": null, "in_space_id": null }),
            json!({ "parent_page_id": page }),
            json!({ "subpages": 1001 }),
        ] {
            let mut bad = good.clone();
            for (name, value) in changes.as_object().unwrap() {
                bad[name] = value.clone();
            }
            assert!(read(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn what_is_in_an_item_is_one_level_below_it() {
        let (space, page) = (SpaceId::generate(), PageId::generate());
        let item = |thing| TreeItem::new(thing, PageTitle::nearest("A"), None, SubpageCount::MIN);
        let spot = item(TreeThing::Space(space)).inside();
        let top = PageSpot::Top {
            space_id: space,
            depth: 1,
        };
        assert_eq!(spot, top);
        let kind = PageKind::Page;
        let on_top = item(TreeThing::Page {
            id: page,
            kind,
            spot,
        });
        let below = PageSpot::Below {
            parent_page_id: page,
            space_id: Some(space),
            depth: 2,
        };
        assert_eq!(on_top.inside(), below);
    }
}
