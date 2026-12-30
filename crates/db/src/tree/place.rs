//! From where somebody wants a page to go to where that is now.

use sqlx::PgExecutor;
use zettel_api::{AccessLevel, ApiErrorCode, ListEnd, NewPlace, PageId, ParentRef, Side};

use super::Container;
use super::locate::locate;
use super::order::Order;
use crate::write::WorkspaceTx;
use crate::{DbError, Refusal, Scope};

impl Refusal {
    /// For a place beside a page that is in something the caller cannot see. They can see the page, and are told no
    /// more about what it is in than the tree does.
    pub(crate) const BESIDE_IN_HIDDEN: Self = Self::new(
        ApiErrorCode::Forbidden,
        "the page to go before or after is in something that you cannot open: choose another place",
    );

    /// For a place beside a page in the trash. The tree shows it to nobody, so nobody would see where the page has gone.
    pub(crate) const BESIDE_TRASHED: Self = Self::new(
        ApiErrorCode::PageTrashed,
        "the page to go before or after is in the trash: choose another place",
    );
}

impl From<NewPlace> for Order<PageId> {
    fn from(place: NewPlace) -> Self {
        match place {
            NewPlace::In { end, .. } => match end {
                ListEnd::First => Self::First,
                ListEnd::Last => Self::Last,
            },
            NewPlace::NextTo { page_id, side, .. } => match side {
                Side::Before => Self::Before(page_id),
                Side::After => Self::After(page_id),
            },
        }
    }
}

/// What a page will be in that goes to `place`: for a place beside another page, whatever that one is in now. Ask with
/// the workspace's lock held if a page is put there by it: that other page can go somewhere else at any time.
///
/// Whether anything may be put in it is not said here. `WorkspaceTx::container` does.
///
/// # Errors
///
/// [`Refusal::no_sibling`] if there is no such page, the caller cannot see it, or it is not in what the place says;
/// [`Refusal::BESIDE_TRASHED`] and [`Refusal::BESIDE_IN_HIDDEN`]. Otherwise fails if the query fails.
pub(super) async fn parent_at(
    conn: impl PgExecutor<'_>,
    scope: &Scope,
    place: NewPlace,
) -> Result<ParentRef, DbError> {
    let (page_id, side, within) = match place {
        NewPlace::In { parent, .. } => return Ok(parent),
        NewPlace::NextTo {
            page_id,
            side,
            within,
        } => (page_id, side, within),
    };
    let elsewhere = Refusal::no_sibling(side);
    let (beside, _) = match locate(conn, scope, page_id, AccessLevel::View).await {
        Err(DbError::Refused(Refusal::NO_PAGE)) => return Err(elsewhere.into()),
        found => found?,
    };
    if beside.trash_root().is_some() {
        return Err(Refusal::BESIDE_TRASHED.in_field(side.field()).into());
    }
    let hidden = Refusal::BESIDE_IN_HIDDEN.in_field(side.field());
    let parent = beside.parent().ok_or(hidden)?;
    if within.is_some_and(|within| within != parent) {
        return Err(elsewhere.into());
    }
    Ok(parent)
}

impl WorkspaceTx {
    /// Where to put a page, and its place in the order there.
    ///
    /// # Errors
    ///
    /// As for [`parent_at`] and for [`WorkspaceTx::container`].
    pub(super) async fn place(
        &mut self,
        place: NewPlace,
        need: AccessLevel,
    ) -> Result<(Container, Order<PageId>), DbError> {
        let scope = self.scope().clone();
        let parent = parent_at(self.conn(), &scope, place).await?;
        Ok((self.container(parent, need).await?, place.into()))
    }
}
