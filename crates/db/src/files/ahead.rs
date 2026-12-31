//! Files that come before the text that shows them.
//!
//! They are on no page yet, and nobody sees them. Their bytes have taken room, as those of every file on its way
//! ([`Incoming`]), and what is all there is a [`WaitsForPage`]. It becomes a file in one of two ways:
//!
//! - **with its page**, in the transaction that makes the page and stores its text (`Db::create_page_with`). So there is one
//!   commit with all of it, or nothing;
//! - **on a page that is there**, as a step before the text is written ([`Db::put_as_step`]).
//!
//! If neither happens, or the server ends before that, the bytes go like those of an upload that broke off.

use zettel_api::{FileId, FileName, PageId, StoredFile};

use super::incoming::{Announced, Incoming};
use super::read::stored_file;
use super::store::Stored;
use super::upload::{NewFile, Storing, Upload, put_as_they_are};
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, PageAccess, Refusal, Scope, StepName};

/// Where an [`Upload`] goes that waits for its text.
#[derive(Debug, Clone, Copy)]
pub struct NoPageYet;

/// A file whose bytes are all stored, and that is on no page. Its id is known, so a text can name it.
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

    /// The same for a page in the workspace of `by`.
    fn on(&self, page: PageId, by: &Scope) -> Result<NewFile<'_>, DbError> {
        if self.incoming.blob().workspace != by.workspace_id() {
            let error = anyhow::anyhow!("a file waits for a page of another workspace");
            return Err(DbError::Internal(error));
        }
        Ok(NewFile {
            page,
            id: self.file.id,
            name: &self.file.name,
            incoming: &self.incoming,
            stored: &self.stored,
        })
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
    let files = files.iter().map(|it| it.on(page, tx.scope()));
    let files = files.collect::<Result<Vec<_>, _>>()?;
    put_as_they_are(tx, &files).await
}

impl Db {
    /// Takes room for a file of the size that is announced, or for its beginning, which waits for a text that `scope` is about
    /// to write. Whether they may is asked before that, and again when they do.
    ///
    /// # Errors
    ///
    /// [`Refusal::FILE_TOO_LARGE`] and [`Refusal::NO_ROOM`], and a refusal for a token that can only read. Otherwise fails if
    /// a query fails.
    pub async fn begin_ahead(
        &self,
        scope: &Scope,
        name: FileName,
        announced: impl Into<Announced>,
    ) -> Result<Upload<NoPageYet>, DbError> {
        self.open_upload((scope, None), name, announced.into(), NoPageYet)
            .await
    }

    /// Looks at a file once all of it is stored. It is on no page before its text is written.
    ///
    /// # Errors
    ///
    /// Fails if less is stored than was announced, or a query fails.
    pub async fn finish_ahead(
        &self,
        upload: Upload<NoPageYet>,
        stored: Stored,
    ) -> Result<WaitsForPage, DbError> {
        let Upload { name, incoming, .. } = upload;
        incoming.check(&stored).await?;
        Ok(WaitsForPage {
            file: stored_file(FileId::generate(), name, stored.media, stored.size)?,
            incoming,
            stored,
        })
    }

    /// Puts a file on a page that is there, as this step before the change which that was let in for. The next request for the
    /// same change finds it with [`Db::stored_as_step`].
    ///
    /// # Errors
    ///
    /// As for [`Db::finish_upload`]. [`DbError::OutcomeUnknown`] if the same request is here twice and the other one has
    /// stored it meanwhile: that one writes the text, and what becomes of it nobody knows yet.
    pub async fn put_as_step(
        &self,
        page: &PageAccess,
        step: Option<StepName>,
        file: &WaitsForPage,
    ) -> Result<(), DbError> {
        let by = Storing::AStep(step).by(page.scope());
        let file = file.on(page.page_id(), &by)?;
        match retry(|| self.put_on_page_once(&by, file)).await {
            Ok(_) => Ok(()),
            Err(DbError::Refused(Refusal::DONE_ALREADY)) => {
                let error = anyhow::anyhow!("the same change is still being made");
                Err(DbError::OutcomeUnknown(error))
            }
            Err(error) => Err(error),
        }
    }
}
