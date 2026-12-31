//! Where pages are. The tree is sent as a flat list, and a reader gets only the pages they may see.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::parts::wire_list;
use crate::{
    AccessLevel, Editor, Icon, OtherName, PageId, PageKind, PageTitle, Position, SpaceId, Timestamp,
};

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

/// Where a page is, as far as the reader may know.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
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

/// A page as the tree shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PageNode {
    pub id: PageId,
    pub kind: PageKind,
    /// `null` when the reader may not open the space.
    pub space_id: Option<SpaceId>,
    pub placement: Placement,
    /// Among its siblings. `null` when the reader may not see what the page is in, a page above it or
    /// the space, because it hints at siblings they may not see either.
    pub position: Option<Position>,
    pub title: PageTitle,
    /// What else the page is called. Whoever can read the title can read these.
    pub other_names: Vec<OtherName>,
    pub icon: Option<Icon>,
    /// What the reader may do with the page.
    pub level: AccessLevel,
    /// When the title or the text was last edited. Moving or sharing the page does not change it.
    pub updated_at: Timestamp,
    /// Who did that. `null` if nobody knows, or that account is gone.
    pub edited_by: Option<Editor>,
    /// Whether a public link shows it now, its own or that of a page above: then anybody who has the address reads it,
    /// without an account.
    pub is_public: bool,
}

wire_list! {
    /// The pages that were asked for by id, without those that the reader cannot open.
    PagesById of PageNode, whole
}

wire_list! {
    /// The pages of the tree, by id, without those in the trash and without the rows of the databases that
    /// the reader can open: a row is asked for by its id, or with the rows of its database. A page below a row is here,
    /// and names that row as what it is in.
    TreePage of PageNode, after PageId, at most 5000
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    PagesById::export_all(config)?;
    ParentRef::export_all(config)?;
    PageOrder::export_all(config)?;
    TreePage::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::UserId;

    #[test]
    fn a_page_below_a_hidden_one_has_no_position() {
        let node = json!({
            "id": PageId::generate(),
            "kind": "page",
            "space_id": null,
            "placement": { "at": "detached" },
            "position": null,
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
            (read.placement, &read.position),
            (Placement::Detached, &None)
        );
        assert_eq!(serde_json::to_value(read).unwrap(), node);
    }
}
