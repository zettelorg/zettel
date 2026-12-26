//! Where pages are. The tree is sent as a flat list, and a reader gets only the pages they may see.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::{AccessLevel, Icon, PageId, PageTitle, Position, SpaceId, Timestamp};

/// What a page is put in: the top of a space, or another page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "in", rename_all = "snake_case")]
pub enum ParentRef {
    Space { space_id: SpaceId },
    Page { page_id: PageId },
}

/// Where a page goes among its siblings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "to", rename_all = "snake_case")]
pub enum PageOrder {
    First,
    Last,
    Before { page_id: PageId },
    After { page_id: PageId },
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
    /// `null` when the reader may not open the space.
    pub space_id: Option<SpaceId>,
    pub placement: Placement,
    pub position: Position,
    pub title: PageTitle,
    pub icon: Option<Icon>,
    /// What the reader may do with the page.
    pub level: AccessLevel,
    /// When the title or the text was last edited. Moving or sharing the page does not change it.
    pub updated_at: Timestamp,
}

/// Up to 5,000 pages of the tree, by id, without those in the trash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct TreePage {
    pub pages: Vec<PageNode>,
    /// The last id of this part, to ask for the next one with; `null` on the last part.
    pub next: Option<PageId>,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    ParentRef::export_all(config)?;
    PageOrder::export_all(config)?;
    TreePage::export_all(config)
}
