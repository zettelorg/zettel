//! Making pages.

use zettel_api::{
    AccessLevel, AccessListId, Icon, Made, NewPlace, Page, PageDraft, PageId, PageTitle, Position,
    TagName,
};

use super::Container;
use super::announce::announce_new;
use super::locked::finds_container;
use super::order::position_in;
use super::place::parent_at;
use super::read::read_page;
use crate::access::list_in;
use crate::body::{FirstBody, Writer, seed_bodies};
use crate::editor::{EditedBy, edit_columns, edit_values};
use crate::files::{WaitsForPage, put_on_new_page};
use crate::inbox::Begins;
use crate::tags::{TagsBefore, put_on_a_new_page};
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Scope};

/// A page that was just made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MadePage {
    pub page: Page,
    /// The names of its tags, as they are written.
    pub tags: Vec<TagName>,
}

/// What a new page is made with, beside its place.
#[derive(Debug, Clone, Copy)]
pub(super) struct Draft<'a> {
    pub(super) id: PageId,
    pub(super) position: &'a Position,
    pub(super) title: &'a PageTitle,
    pub(super) icon: Option<&'a Icon>,
}

/// The text that a page is made with, and the files that came with it.
#[derive(Debug, Clone, Copy)]
pub struct FirstText<'a> {
    pub writer: &'a Writer,
    pub body: &'a FirstBody,
    pub files: &'a [&'a WaitsForPage],
}

/// Makes a page without a text and without tags, in the transaction of the caller, and announces it.
///
/// # Errors
///
/// As for `WorkspaceTx::place`, where the caller needs `edit`. Otherwise fails if a query fails.
pub(crate) async fn make_page(tx: &mut WorkspaceTx, new: &PageDraft) -> Result<PageId, DbError> {
    let (place, order) = tx.place(new.place, AccessLevel::Edit).await?;
    let id = PageId::generate();
    let draft = Draft {
        id,
        position: &position_in(tx, &place, order).await?,
        title: &new.title,
        icon: new.icon.as_ref(),
    };
    let list = insert(tx, &place, draft, EditedBy::Caller).await?;
    announce_new(tx, [(id, list)]);
    Ok(id)
}

/// Stores a page in `place`, with the access list that applies there. Announces nothing, because the page
/// may get another list right away.
pub(super) async fn insert(
    tx: &mut WorkspaceTx,
    place: &Container,
    draft: Draft<'_>,
    by: EditedBy,
) -> Result<AccessListId, DbError> {
    place.belongs_to(tx)?;
    let list = list_in(tx, place).await?;
    let (author, via, token) = by.values(tx.scope());
    sqlx::query(concat!(
        "INSERT INTO pages (workspace_id, id, space_id, parent_id, position, access_list_id, title,
                            icon, created_by, ",
        edit_columns!(),
        ") VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, ",
        edit_values!("$9", "$10", "$11"),
        ")"
    ))
    .bind(tx.scope().workspace_id().0)
    .bind(draft.id.0)
    .bind(place.space_id().0)
    .bind(place.parent_id().map(|parent| parent.0))
    .bind(draft.position.as_str())
    .bind(list.0)
    .bind(draft.title.as_str())
    .bind(draft.icon.map(Icon::as_str))
    .bind(author)
    .bind(via)
    .bind(token)
    .execute(tx.conn())
    .await?;
    Ok(list)
}

impl Db {
    /// Makes a page without any text.
    ///
    /// # Errors
    ///
    /// As for [`Db::create_page_with`].
    pub async fn create_page(&self, scope: &Scope, new: &PageDraft) -> Result<Page, DbError> {
        Ok(self.create_page_with(scope, new, None).await?.page)
    }

    /// Whether the caller may make a page there now. It is asked again when the page is made: this is for whoever has
    /// work to do before that, which nobody should be able to cause who may not. So it waits for nobody who writes in
    /// the workspace.
    ///
    /// # Errors
    ///
    /// `forbidden` for a program that may only read, and as for `WorkspaceTx::place`, where the caller needs `edit`. Otherwise fails
    /// if a query fails.
    pub async fn may_create_in(&self, scope: &Scope, place: NewPlace) -> Result<(), DbError> {
        scope.may_write()?;
        let parent = parent_at(&self.pool, scope, place).await?;
        finds_container(&self.pool, scope, parent, AccessLevel::Edit).await
    }

    /// Makes a page together with its tags, its first text and the files of that: all of it is stored, or nothing is.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::place`, where the caller needs `edit`. `Refusal::NO_TAG_TO_USE` about the first tag that a
    /// caller does not know who cannot make one, and `conflict` if the workspace would have more than 5,000 tags.
    /// [`Refusal::NO_ROOM`] and [`Refusal::UPLOAD_ENDED`] for the files. Fails if the writer is not the newest. Otherwise
    /// fails if a query fails.
    ///
    /// [`Refusal::NO_ROOM`]: crate::Refusal::NO_ROOM
    /// [`Refusal::UPLOAD_ENDED`]: crate::Refusal::UPLOAD_ENDED
    pub async fn create_page_with(
        &self,
        scope: &Scope,
        new: &PageDraft,
        text: Option<FirstText<'_>>,
    ) -> Result<MadePage, DbError> {
        retry(|| self.create_page_once(scope, new, text)).await
    }

    async fn create_page_once(
        &self,
        scope: &Scope,
        new: &PageDraft,
        text: Option<FirstText<'_>>,
    ) -> Result<MadePage, DbError> {
        let seen = match new.tags.as_slice() {
            [] => TagsBefore::NotAsked,
            [..] => self.tags_to_name(scope).await?,
        };
        let mut tx = self.write_in(scope).await?;
        let (place, order) = tx.place(new.place, AccessLevel::Edit).await?;
        let id = PageId::generate();
        let draft = Draft {
            id,
            position: &position_in(&mut tx, &place, order).await?,
            title: &new.title,
            icon: new.icon.as_ref(),
        };
        let list = insert(&mut tx, &place, draft, EditedBy::Caller).await?;
        if let Some(FirstText {
            writer,
            body,
            files,
        }) = text
        {
            put_on_new_page(&mut tx, id, files).await?;
            seed_bodies(&mut tx, writer, Begins::Written, &[(id, body)]).await?;
        }
        let tags = put_on_a_new_page(&mut tx, seen, id, &new.tags).await?;
        announce_new(&mut tx, [(id, list)]);
        tx.tell_made(Made::Page { page_id: id });
        let page = read_page(tx.conn(), scope, id).await?;
        tx.commit().await?;
        Ok(MadePage { page, tags })
    }
}
