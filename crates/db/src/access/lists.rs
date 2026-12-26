//! Which list a page has.

use anyhow::anyhow;
use uuid::Uuid;
use zettel_api::{AccessListId, PageId, SharingMode, SpaceId};

use crate::DbError;
use crate::tree::Container;
use crate::write::WorkspaceTx;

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

    /// The list that belongs to the page itself, if it has one.
    #[must_use]
    pub fn own(self) -> Option<AccessListId> {
        match self {
            Self::Inherited(_) => None,
            Self::Extended { own, .. } | Self::Restricted(own) => Some(own),
        }
    }

    /// The list that a page adds to, or that it has without one of its own. `None` for one that stands
    /// alone.
    #[must_use]
    pub fn above(self) -> Option<AccessListId> {
        match self {
            Self::Inherited(above) | Self::Extended { parent: above, .. } => Some(above),
            Self::Restricted(_) => None,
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

/// The list of a page that is put in `place` now and has none of its own. Ask for it right before the
/// page is stored, and do not keep it: a [`Container`] does not have it, because the list there may
/// have changed since it was found, in the same transaction.
///
/// # Errors
///
/// [`DbError::Internal`] if `place` was found in another transaction, or is no place for a page any
/// more: it is in the trash or in another space. Otherwise fails if the query fails.
pub(crate) async fn list_in(
    tx: &mut WorkspaceTx,
    place: &Container,
) -> Result<AccessListId, DbError> {
    place.belongs_to(tx)?;
    stored_list(tx, place.space_id(), place.parent_id()).await
}

/// The list that decides at the top of a space, or directly below a page in it that is not in the
/// trash, as it is stored now.
pub(crate) async fn stored_list(
    tx: &mut WorkspaceTx,
    space: SpaceId,
    parent: Option<PageId>,
) -> Result<AccessListId, DbError> {
    let list: Option<Uuid> = sqlx::query_scalar(
        "SELECT p.access_list_id FROM pages p
          WHERE p.workspace_id = $1 AND p.space_id = $2 AND p.id = $3 AND p.trashed_at IS NULL
         UNION ALL
         SELECT l.id FROM access_lists l
          WHERE l.workspace_id = $1 AND l.space_id = $2 AND l.page_id IS NULL AND $3::uuid IS NULL",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(space.0)
    .bind(parent.map(|parent| parent.0))
    .fetch_optional(tx.conn())
    .await?;
    list.map(AccessListId).ok_or_else(|| {
        DbError::Internal(anyhow!("a page would go where there is no place for one"))
    })
}
