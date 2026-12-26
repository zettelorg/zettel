//! Which list a page has.

use zettel_api::{AccessListId, SharingMode};

/// Which access list decides about a page. Moving, restricting and inheriting are a `match` on this
/// and on nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageList {
    /// No list of its own: the nearest one above it.
    Inherited(AccessListId),
    /// Its own list, which adds to `parent`, the nearest one above it.
    Extended {
        own: AccessListId,
        parent: AccessListId,
    },
    /// Its own list, which stands alone.
    Restricted(AccessListId),
}

impl PageList {
    /// The list that decides, which is what `pages.access_list_id` holds.
    #[must_use]
    pub fn effective(self) -> AccessListId {
        match self {
            Self::Inherited(list) | Self::Extended { own: list, .. } | Self::Restricted(list) => {
                list
            }
        }
    }

    /// How the share dialog calls it.
    #[must_use]
    pub fn mode(self) -> SharingMode {
        match self {
            Self::Inherited(_) => SharingMode::Inherited,
            Self::Extended { .. } => SharingMode::Extended,
            Self::Restricted(_) => SharingMode::Restricted,
        }
    }
}
