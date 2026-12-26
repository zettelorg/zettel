//! Making pages.

use zettel_api::{AccessLevel, AccessListId, Icon, NewPage, Page, PageId, PageTitle, Position};

use super::Container;
use super::announce::announce;
use super::order::position_in;
use super::read::read_page;
use crate::access::list_in;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, PageSet, Scope};

/// What a new page is made with, beside its place.
#[derive(Debug, Clone, Copy)]
pub(super) struct Draft<'a> {
    pub(super) position: &'a Position,
    pub(super) title: &'a PageTitle,
    pub(super) icon: Option<&'a Icon>,
}

/// Stores a page in `place`, with the access list that applies there. Announces nothing, because the page
/// may get another list right away.
pub(super) async fn insert(
    tx: &mut WorkspaceTx,
    place: &Container,
    draft: Draft<'_>,
) -> Result<(PageId, AccessListId), DbError> {
    place.belongs_to(tx)?;
    let (page, list) = (PageId::generate(), list_in(tx, place).await?);
    sqlx::query(
        "INSERT INTO pages (workspace_id, id, space_id, parent_id, position, access_list_id, title,
                            icon, created_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(page.0)
    .bind(place.space_id().0)
    .bind(place.parent_id().map(|parent| parent.0))
    .bind(draft.position.as_str())
    .bind(list.0)
    .bind(draft.title.as_str())
    .bind(draft.icon.map(Icon::as_str))
    .bind(tx.scope().user_id().0)
    .execute(tx.conn())
    .await?;
    Ok((page, list))
}

/// For pages that are new, or back from the trash.
pub(super) fn announce_new(
    tx: &mut WorkspaceTx,
    pages: impl IntoIterator<Item = (PageId, AccessListId)>,
) {
    announce(tx, pages, |after, page_ids| PageSet::Appeared {
        after,
        page_ids,
    });
}

impl Db {
    /// Makes a page.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::container`, where the caller needs `edit`, and
    /// `bad_request` if the order names no page there that they can see. Otherwise fails if a query
    /// fails.
    pub async fn create_page(&self, scope: &Scope, new: &NewPage) -> Result<Page, DbError> {
        retry(|| self.create_page_once(scope, new)).await
    }

    async fn create_page_once(&self, scope: &Scope, new: &NewPage) -> Result<Page, DbError> {
        let mut tx = self.write_in(scope).await?;
        let place = tx.container(new.parent, AccessLevel::Edit).await?;
        let draft = Draft {
            position: &position_in(&mut tx, &place, new.order, None).await?,
            title: &new.title,
            icon: new.icon.as_ref(),
        };
        let made = insert(&mut tx, &place, draft).await?;
        announce_new(&mut tx, [made]);
        let page = read_page(tx.conn(), scope, made.0).await?;
        tx.commit().await?;
        Ok(page)
    }
}
