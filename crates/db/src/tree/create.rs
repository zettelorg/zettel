//! Making pages.

use zettel_api::{
    AccessLevel, AccessListId, Icon, Made, NewPlace, Page, PageDraft, PageId, PageTitle, Position,
};

use super::Container;
use super::announce::announce_new;
use super::facts::about;
use super::locked::finds_container;
use super::order::position_in;
use super::place::parent_at;
use super::read::read_page;
use super::way::Way;
use crate::access::list_in;
use crate::body::{FirstBody, Writer, seed_bodies};
use crate::editor::edited_by_caller;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Scope};

/// What a new page is made with, beside its place.
#[derive(Debug, Clone, Copy)]
pub(super) struct Draft<'a> {
    pub(super) id: PageId,
    pub(super) position: &'a Position,
    pub(super) title: &'a PageTitle,
    pub(super) icon: Option<&'a Icon>,
}

/// A page that was made just now, as whoever made it sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MadePage {
    pub page: Page,
    pub way: Way,
}

/// Stores a page in `place`, with the access list that applies there. Announces nothing, because the page
/// may get another list right away.
pub(super) async fn insert(
    tx: &mut WorkspaceTx,
    place: &Container,
    draft: Draft<'_>,
) -> Result<AccessListId, DbError> {
    place.belongs_to(tx)?;
    let list = list_in(tx, place).await?;
    sqlx::query(
        "INSERT INTO pages (workspace_id, id, space_id, parent_id, position, access_list_id, title,
                            icon, created_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(draft.id.0)
    .bind(place.space_id().0)
    .bind(place.parent_id().map(|parent| parent.0))
    .bind(draft.position.as_str())
    .bind(list.0)
    .bind(draft.title.as_str())
    .bind(draft.icon.map(Icon::as_str))
    .bind(tx.scope().user_id().0)
    .execute(tx.conn())
    .await?;
    edited_by_caller(tx, &[draft.id]).await?;
    Ok(list)
}

impl Db {
    /// Makes a page without any text.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::place`, where the caller needs `edit`. Otherwise fails if a query fails, or if there is a text: see [`Db::create_page_with`].
    pub async fn create_page(&self, scope: &Scope, new: &PageDraft) -> Result<MadePage, DbError> {
        retry(|| self.create_page_once(scope, new, None)).await
    }

    /// Whether the caller may make a page there now. It is asked again when the page is made: this is for whoever has
    /// work to do before that, which nobody should be able to cause who may not. So it waits for nobody who writes in
    /// the workspace.
    ///
    /// # Errors
    ///
    /// [`Refusal::TOKEN_TOO_WEAK`], and as for `WorkspaceTx::place`, where the caller needs `edit`. Otherwise fails
    /// if a query fails.
    ///
    /// [`Refusal::TOKEN_TOO_WEAK`]: crate::Refusal::TOKEN_TOO_WEAK
    pub async fn may_create_in(&self, scope: &Scope, place: NewPlace) -> Result<(), DbError> {
        scope.may_write()?;
        let parent = parent_at(&self.pool, scope, place).await?;
        finds_container(&self.pool, scope, parent, AccessLevel::Edit).await
    }

    /// Makes a page together with its first text, which `body` was made of `new.markdown`: both are stored, or
    /// neither is.
    ///
    /// # Errors
    ///
    /// As for [`Db::create_page`]. Fails if `writer` is not the newest.
    pub async fn create_page_with(
        &self,
        scope: &Scope,
        new: &PageDraft,
        (writer, body): (&Writer, &FirstBody),
    ) -> Result<MadePage, DbError> {
        retry(|| self.create_page_once(scope, new, Some((writer, body)))).await
    }

    async fn create_page_once(
        &self,
        scope: &Scope,
        new: &PageDraft,
        text: Option<(&Writer, &FirstBody)>,
    ) -> Result<MadePage, DbError> {
        if new.markdown.is_some() != text.is_some() {
            let error = anyhow::anyhow!("a new page would not have the text that was sent for it");
            return Err(DbError::Internal(error));
        }
        let mut tx = self.write_in(scope).await?;
        let (place, order) = tx.place(new.place, AccessLevel::Edit).await?;
        let id = PageId::generate();
        let draft = Draft {
            id,
            position: &position_in(&mut tx, &place, order, None).await?,
            title: &new.title,
            icon: new.icon.as_ref(),
        };
        let list = insert(&mut tx, &place, draft).await?;
        if let Some((writer, body)) = text {
            seed_bodies(&mut tx, writer, &[(id, body)]).await?;
        }
        announce_new(&mut tx, [(id, list)]);
        tx.tell_made(Made::Page { page_id: id });
        let page = read_page(tx.conn(), scope, id).await?;
        let way = about(tx.conn(), scope, id).await?.way;
        tx.commit().await?;
        Ok(MadePage { page, way })
    }
}
