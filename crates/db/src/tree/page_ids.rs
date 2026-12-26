//! A bounded number of pages to ask for.

use zettel_api::PageId;

/// 1 to 100 ids of pages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageIds(Vec<PageId>);

/// How many ids there may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("ask for 1 to {} pages at a time", PageIds::MAX)]
pub struct PageIdsError;

impl PageIds {
    /// As many as one event names, so whoever gets one can fetch all of them at once.
    pub const MAX: usize = 100;

    #[must_use]
    pub fn as_slice(&self) -> &[PageId] {
        &self.0
    }
}

impl TryFrom<Vec<PageId>> for PageIds {
    type Error = PageIdsError;

    fn try_from(ids: Vec<PageId>) -> Result<Self, Self::Error> {
        if (1..=Self::MAX).contains(&ids.len()) {
            Ok(Self(ids))
        } else {
            Err(PageIdsError)
        }
    }
}
