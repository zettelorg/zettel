//! One page of an export, read when its turn comes, by the functions that every reader of a page goes through.

use zettel_api::{AccessLevel, FileId, PageId, StoredFile, Tag};
use zettel_db::{Db, DbError, PageAccess, PagePlace, Refusal, Scope};
use zettel_doc::markdown::Names;
use zettel_export::{PageContent, PageData};

use crate::AppState;
use crate::app_error::AppError;
use crate::content::{Claim, Content, Found, NameBook, read_for_export};

/// A page that was read, with the memory for what is made of it.
#[derive(Debug)]
pub(super) struct Read {
    /// For the files, which come after the page.
    pub(super) access: PageAccess,
    pub(super) data: PageData,
    /// `None` for a page whose content is damaged, of which there is nothing to keep.
    pub(super) claim: Option<Claim>,
}

/// How often a page is asked for again when there is no memory for it. Each time it waited for some.
const TRIES: u32 = 6;

/// Reads a page as `scope` sees it now. `None`: it is gone, in the trash or closed to them since the plan was
/// made, at whichever moment that turns out.
///
/// # Errors
///
/// `page_busy` if there is no memory for it for a minute.
pub(super) async fn read(
    state: &AppState,
    scope: &Scope,
    id: PageId,
) -> Result<Option<Read>, AppError> {
    let mut tries = 1;
    loop {
        match read_live(state, scope, id).await {
            Err(AppError::Database(DbError::Refused(Refusal::NO_PAGE))) => return Ok(None),
            Err(AppError::PageBusy) if tries < TRIES => tries += 1,
            read => return read,
        }
    }
}

async fn read_live(state: &AppState, scope: &Scope, id: PageId) -> Result<Option<Read>, AppError> {
    let db = state.db();
    let access = db.page_access(scope, id, AccessLevel::View).await?;
    match access.place() {
        PagePlace::Live => {}
        PagePlace::InTrash => return Ok(None),
    }
    let asked = tokio::try_join!(
        db.page(&access),
        db.tags_on_page(&access),
        files(db, &access)
    );
    let (page, tags, files) = asked?;
    let (content, names, claim) = match read_for_export(state, &access).await? {
        Found::Whole((Content { blocks, .. }, claim)) => {
            let mut book = NameBook::new(db, scope);
            book.learn(&blocks).await?;
            let names = book.names().clone();
            (PageContent::Whole { blocks }, names, Some(claim))
        }
        Found::Damaged(_) => (PageContent::Damaged, Names::default(), None),
    };
    let data = PageData {
        page,
        tags: tags.iter().map(|tag: &Tag| tag.id).collect(),
        files,
        content,
        names,
    };
    Ok(Some(Read {
        access,
        data,
        claim,
    }))
}

/// All files of a page whose bytes are there, oldest first.
async fn files(db: &Db, page: &PageAccess) -> Result<Vec<StoredFile>, DbError> {
    let (mut files, mut after): (Vec<StoredFile>, Option<FileId>) = (Vec::new(), None);
    loop {
        let part = db.page_files(page, after).await?;
        files.extend(part.files);
        match part.next {
            Some(next) => after = Some(next),
            None => return Ok(files),
        }
    }
}
