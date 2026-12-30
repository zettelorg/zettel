//! From bytes that arrive to a file that its page shows, once for each request, however often that is sent.
//!
//! A page that is to show the file is another commit than the file: the room of the page stores what is on it. So
//! the file is a step before the change (`Upload::before_the_change`), with a name of its own that is made of the
//! `Change-Key`, and the edit that shows it has the name of the change. Whatever fails between the two, the file is there,
//! and the error says so with the line that shows it ([`AppError::NotShown`]). Whoever sends the same request again with
//! the same key gets the edit alone: the file of the first one is found, and no second one is put beside it.

use zettel_api::{ShowFile, StoredFile, UploadedFile};
use zettel_db::files::{Stored, Upload};
use zettel_db::{PageAccess, StepNumber};
use zettel_doc::markdown::file_line;

use crate::AppState;
use crate::app_error::AppError;
use crate::content::{may_show, show};

/// A request brings one file.
const THE_FILE: StepNumber = StepNumber(0);

/// Whether the page shows the file that somebody puts on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Showing {
    /// A block has to name it first.
    NotYet,
    AtTheEnd,
}

impl Showing {
    /// As a request says it.
    pub(super) fn of(ShowFile(show): ShowFile) -> Self {
        if show { Self::AtTheEnd } else { Self::NotYet }
    }
}

/// Puts on `page` what `arriving` brings, which is only waited for if this request has not brought it before.
pub(super) async fn put(
    state: &AppState,
    page: &PageAccess,
    showing: Showing,
    arriving: impl Future<Output = Result<(Upload, Stored), AppError>>,
) -> Result<UploadedFile, AppError> {
    let file = match showing {
        Showing::NotYet => {
            let (upload, stored) = arriving.await?;
            state.db().finish_upload(upload, stored).await?
        }
        Showing::AtTheEnd => {
            may_show(state, page).await?;
            let file = as_step(state, page, THE_FILE, arriving).await?;
            let shown = show(state, page, &file).await;
            shown.map_err(|error| AppError::NotShown {
                file: Box::new(file.clone()),
                error: Box::new(error),
            })?;
            file
        }
    };
    let markdown = file_line(&file);
    Ok(UploadedFile::new(file, markdown))
}

/// Stores what `arriving` brings as this step before the change, or finds what the same request has stored before. A
/// request that brings several files with a text has a step for each, by its place among them.
async fn as_step(
    state: &AppState,
    page: &PageAccess,
    step: StepNumber,
    arriving: impl Future<Output = Result<(Upload, Stored), AppError>>,
) -> Result<StoredFile, AppError> {
    let db = state.db();
    if let Some(file) = db.stored_as_step(page, step).await? {
        return Ok(file);
    }
    let (upload, stored) = arriving.await?;
    let upload = upload.before_the_change(step);
    Ok(db.finish_upload(upload, stored).await?)
}
