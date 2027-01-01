//! One page of an export, read when its turn comes, by the functions that every reader of a page goes through.

use zettel_api::{Database, FileId, PageId, PageKind, PartOf, StoredFile};
use zettel_db::{Db, DbError, PageAccess, PagePlace, Refusal, Scope};
use zettel_doc::markdown::Names;
use zettel_export::{DatabaseRecord, PageContent, PageData};

use super::threads::Threads;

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
    /// Its threads of comments, which come after it. `None` for a page without any.
    pub(super) threads: Option<Threads>,
}

/// How often a page is asked for again when there is no memory for it. Each time it waited for some.
const TRIES: u32 = 6;

/// Reads a page as its reader sees it now, and says who that is by now. No page: it is gone, in the trash or
/// closed to them since the plan was made, at whichever moment that turns out.
///
/// The first question of every page is also the one about what the reader came in with, so nobody whose session
/// or token has ended gets one page more.
///
/// # Errors
///
/// What [`Db::enter_again_at`] refuses, and `page_busy` if there is no memory for the page for a minute.
pub(super) async fn read(
    state: &AppState,
    scope: &Scope,
    id: PageId,
) -> Result<(Scope, Option<Read>), AppError> {
    let mut tries = 1;
    loop {
        let (scope, access) = state.db().enter_again_at(scope, id).await?;
        let Some(access) = access.filter(|page| page.place() == PagePlace::Live) else {
            return Ok((scope, None));
        };
        match read_live(state, access).await {
            Ok(read) => return Ok((scope, Some(read))),
            // It went away between two questions.
            Err(AppError::Database(DbError::Refused(Refusal::NO_PAGE))) => {
                return Ok((scope, None));
            }
            Err(AppError::PageBusy) if tries < TRIES => tries += 1,
            Err(error) => return Err(error),
        }
    }
}

async fn read_live(state: &AppState, access: PageAccess) -> Result<Read, AppError> {
    let db = state.db();
    let asked = tokio::try_join!(
        db.page(&access),
        db.tags_on_page(&access),
        files(db, &access),
        db.page_properties(&access),
        Threads::begin(db, &access)
    );
    let (page, tags, files, properties, threads) = asked?;
    let database = match page.kind {
        PageKind::Page => None,
        PageKind::Database => {
            let Database { columns, views, .. } = db.database(&access).await?;
            Some(DatabaseRecord { columns, views })
        }
    };
    let named = database.as_ref().map(DatabaseRecord::tags_in_filters);
    let filter_tags = match named.filter(|named| !named.is_empty()) {
        Some(named) => {
            let mut known = db.tags(access.scope()).await?;
            known.retain(|tag| named.contains(&tag.id));
            known
        }
        None => Vec::new(),
    };
    let (content, names, claim) = match read_for_export(state, &access).await? {
        Found::Whole((Content { blocks, .. }, claim)) => {
            let mut book = NameBook::new(db, access.scope());
            book.learn(&blocks).await?;
            let names = book.names().clone();
            (PageContent::Whole { blocks }, names, Some(claim))
        }
        Found::Damaged(_) => (PageContent::Damaged, Names::default(), None),
    };
    let data = PageData {
        page,
        tags,
        files,
        properties: properties.items,
        database,
        filter_tags,
        content,
        names,
        threads: match threads {
            Some(_) => zettel_export::Threads::Follow,
            None => zettel_export::Threads::None,
        },
    };
    Ok(Read {
        access,
        data,
        claim,
        threads,
    })
}

/// All files of a page whose bytes are there, oldest first.
async fn files(db: &Db, page: &PageAccess) -> Result<Vec<StoredFile>, DbError> {
    let (mut files, mut after): (Vec<StoredFile>, Option<FileId>) = (Vec::new(), None);
    loop {
        let part = db.page_files(page, PartOf::behind(after)).await?;
        files.extend(part.items);
        after = part.next;
        if after.is_none() {
            return Ok(files);
        }
    }
}
