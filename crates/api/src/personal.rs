//! What a member keeps for themselves: favourites, and the pages they opened last.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::{PageId, PageOrder, Position, Timestamp};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Favorite {
    pub page_id: PageId,
    /// Among the member's favourites, not in the tree.
    pub position: Position,
}

/// Where a favourite goes among the others. `before` and `after` name another favourite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct SetFavorite {
    pub order: PageOrder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct RecentPage {
    pub page_id: PageId,
    pub visited_at: Timestamp,
    /// How often the member opens the page, in thousandths of a visit. A visit counts half after 30
    /// days.
    pub score_milli: u32,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    Favorite::export_all(config)?;
    SetFavorite::export_all(config)?;
    RecentPage::export_all(config)
}
