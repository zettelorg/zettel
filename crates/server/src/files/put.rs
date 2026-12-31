//! From bytes that arrive to a file that its page shows, once for each request, however often that is sent.
//!
//! A page that is to show the file is another commit than the file: the room of the page stores what is on it. So
//! the file is a step before the change (`Upload::before_the_change`), with a name of its own that is made of that of
//! the change, and the edit that shows it has the name of the change itself. Whatever fails between the two, the file is there,
//! and the error says so with the line that shows it ([`AppError::NotShown`]). The same under the same name is the edit
//! alone, if that is missing: the file of the first time is found, and no second one is put beside it. The name is the
//! `Change-Key` of an upload, and that of the whole fetch for a file that is fetched (`coming.rs`).
//!
//! **Nobody stops between the two.** [`put`] runs in a task that the server waits for, and not in the request: whoever has
//! sent all of a file and leaves has it on the page.

use std::pin::Pin;

use zettel_api::{ShowFile, StoredFile, UploadedFile};
use zettel_db::files::{Stored, Upload};
use zettel_db::{DbError, PageAccess, Refusal, Scope, StepName, StepNumber};
use zettel_doc::markdown::uploaded;

use crate::AppState;
use crate::app_error::AppError;
use crate::content::show;

/// A request brings one file.
const THE_FILE: StepNumber = StepNumber(0);

/// Whether the page shows the file that somebody puts on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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

/// Puts on `page` what `arriving` brings. If the page is to show it, that is only waited for if it was not brought before
/// under the same name, and [`may_show`](crate::content::may_show) has let the caller at the page.
pub(super) async fn put(
    state: &AppState,
    page: &PageAccess,
    showing: Showing,
    arriving: Pin<Box<impl Future<Output = Result<(Upload, Stored), AppError>>>>,
) -> Result<UploadedFile, AppError> {
    let file = match showing {
        Showing::NotYet => {
            let (upload, stored) = arriving.await?;
            state.db().finish_upload(upload, stored).await?
        }
        Showing::AtTheEnd => {
            let step = page.scope().change().map(|change| change.step(THE_FILE));
            let file = as_step(state, page, step, arriving).await?;
            match show(state, page, &file).await {
                // Under this name nothing else is shown, so it is there already.
                Ok(()) | Err(AppError::Database(DbError::Refused(Refusal::DONE_ALREADY))) => file,
                Err(error) => return Err(not_shown(state, page.scope(), vec![file], error)),
            }
        }
    };
    Ok(uploaded(file))
}

/// The page has these files, and does not show them.
pub(crate) fn not_shown(
    state: &AppState,
    scope: &Scope,
    files: Vec<StoredFile>,
    error: AppError,
) -> AppError {
    if files.is_empty() {
        return error;
    }
    // Whoever made the token reads there that a program has put a file on the page, and so it has. What the answer says
    // later does not change that: see `Db::end_activity`.
    if let Some(line) = scope.activity() {
        state.db().end_activity(line, Ok(()));
    }
    AppError::NotShown {
        files,
        error: Box::new(error),
    }
}

/// Stores what `arriving` brings as this step before the change, or finds what the same request has stored before. `None`:
/// nobody has named the change, so nobody can ask for it again.
async fn as_step(
    state: &AppState,
    page: &PageAccess,
    step: Option<StepName>,
    arriving: impl Future<Output = Result<(Upload, Stored), AppError>>,
) -> Result<StoredFile, AppError> {
    let db = state.db();
    if let Some(step) = step
        && let Some(file) = db.stored_as_step(page, step).await?
    {
        return Ok(file);
    }
    let (upload, stored) = arriving.await?;
    let upload = upload.before_the_change(step);
    Ok(db.finish_upload(upload, stored).await?)
}
