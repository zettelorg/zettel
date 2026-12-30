//! Files that come before their page: whoever makes a page sends them along with its text.
//!
//! No page can have them yet, and nobody sees them. Their bytes have taken room, as those of every file on its way
//! ([`Incoming`]), and what is all there is a [`WaitsForPage`]. It becomes a file in the transaction that makes the page and
//! stores its text (`Db::create_page_with`). So there is one commit with all of it, or nothing: when the page is not made, or
//! the server ends before that, the bytes go like those of an upload that broke off.

use zettel_api::{FileId, FileName, PageId, StoredFile};

use super::incoming::{Announced, Incoming, Purpose};
use super::read::stored_file;
use super::store::{BlobRef, Stored};
use super::upload::{NewFile, only_room, put_as_they_are};
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Scope};

/// A file on its way that is for a page which is not made yet.
#[derive(Debug)]
pub struct ComesAhead {
    /// Whoever asked for it, for what is not their change yet.
    beforehand: Scope,
    name: FileName,
    incoming: Incoming,
}

impl ComesAhead {
    /// Where its bytes go.
    #[must_use]
    pub fn blob(&self) -> &BlobRef {
        self.incoming.blob()
    }

    /// Sees to it that there is room for `bytes` in all, before the last of them is stored.
    ///
    /// # Errors
    ///
    /// As for [`Upload::make_room`](super::Upload::make_room).
    pub async fn make_room(&self, bytes: u64) -> Result<(), DbError> {
        let made = self.incoming.make_room(&self.beforehand, bytes).await;
        made.map_err(only_room)
    }
}

/// A file whose bytes are all stored, and that is on no page. Its id is known, so the text of its page can name it.
#[derive(Debug)]
pub struct WaitsForPage {
    file: StoredFile,
    incoming: Incoming,
    stored: Stored,
}

impl WaitsForPage {
    /// What it will be on its page.
    #[must_use]
    pub fn file(&self) -> &StoredFile {
        &self.file
    }

    /// Whether it is for a page in the workspace of `tx`.
    fn belongs_to(&self, tx: &WorkspaceTx) -> Result<(), DbError> {
        if self.incoming.blob().workspace == tx.scope().workspace_id() {
            return Ok(());
        }
        let error = anyhow::anyhow!("a file waits for a page of another workspace");
        Err(DbError::Internal(error))
    }
}

/// Puts files on a page that `tx` has made. There are few of them, so they fit there.
pub(crate) async fn put_on_new_page(
    tx: &mut WorkspaceTx,
    page: PageId,
    files: &[&WaitsForPage],
) -> Result<(), DbError> {
    if files.is_empty() {
        return Ok(());
    }
    for file in files {
        file.belongs_to(tx)?;
    }
    let files = files.iter().map(|it| NewFile {
        page,
        id: it.file.id,
        name: &it.file.name,
        incoming: &it.incoming,
        stored: &it.stored,
    });
    put_as_they_are(tx, &files.collect::<Vec<_>>()).await
}

impl Db {
    /// Takes room for a file of the size that is announced, or for its beginning, for a page that `scope` is about to make.
    /// Whether they may is asked before that ([`Db::may_create_in`]), and again when they do.
    ///
    /// # Errors
    ///
    /// [`Refusal::TOKEN_TOO_WEAK`], [`Refusal::FILE_TOO_LARGE`] and [`Refusal::NO_ROOM`]. Otherwise fails if a query fails.
    ///
    /// [`Refusal::TOKEN_TOO_WEAK`]: crate::Refusal::TOKEN_TOO_WEAK
    /// [`Refusal::FILE_TOO_LARGE`]: crate::Refusal::FILE_TOO_LARGE
    /// [`Refusal::NO_ROOM`]: crate::Refusal::NO_ROOM
    pub async fn begin_ahead(
        &self,
        scope: &Scope,
        name: FileName,
        announced: impl Into<Announced>,
    ) -> Result<ComesAhead, DbError> {
        let announced = announced.into();
        let beforehand = scope.beforehand();
        let room = announced.first_room();
        let begun = retry(|| self.begin_ahead_once(&beforehand, room)).await;
        Ok(ComesAhead {
            incoming: begun.map_err(only_room)?.for_what_is(announced),
            beforehand,
            name,
        })
    }

    async fn begin_ahead_once(&self, beforehand: &Scope, room: u64) -> Result<Incoming, DbError> {
        let mut tx = self.write_in(beforehand).await?;
        let room = self.take_room(&mut tx, Purpose::File, &[room]).await?;
        tx.commit().await?;
        let incoming = room.into_iter().next();
        incoming.ok_or_else(|| DbError::Internal(anyhow::anyhow!("no room was taken")))
    }

    /// Looks at a file once all of it is stored. It is on no page before that is made.
    ///
    /// # Errors
    ///
    /// Fails if less is stored than was announced, or a query fails.
    pub async fn finish_ahead(
        &self,
        ComesAhead { name, incoming, .. }: ComesAhead,
        stored: Stored,
    ) -> Result<WaitsForPage, DbError> {
        incoming.check(&stored).await?;
        Ok(WaitsForPage {
            file: stored_file(FileId::generate(), name, stored.media, stored.size)?,
            incoming,
            stored,
        })
    }
}
