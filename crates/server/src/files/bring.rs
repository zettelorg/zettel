//! Files that come with a text: a request that writes on a page, or makes one, brings them along, and its text shows them.
//!
//! **All of them are there before one is on a page.** Those that are to be fetched come together, and the request waits once,
//! for all of them (`patience.rs`). If one does not come, or not in time, nothing is written and nothing is stored, and whoever
//! asked hears which. The others wait (`waiting.rs`): the same request finds them, and so does one without the file that was
//! wrong. Files that were sent along are taken in after that, so that a request which has to be sent again for a slow file does
//! not do that twice.
//!
//! - **On a page that is there** ([`Ahead::put_on`]) each is a step before the change, one after the other, with a name of its
//!   own. Whatever ends between the steps, the request under the same name finds those that are done ([`stored_before`]).
//! - **A page that is not made** gets them in the transaction that makes it ([`Ahead::stored_by`]).

use std::sync::Arc;

use futures_util::future::try_join_all;
use zettel_api::{FileContent, FileName, NewFile, StoredFile};
use zettel_db::files::{Announced, WaitsForPage};
use zettel_db::{DbError, PageAccess, Scope, StepName, StepNumber};

use super::coming::{Fetch, Wanted};
use super::fetch::FromWeb;
use super::patience::{AFTER_THE_FILES, Waits};
use super::put::not_shown;
use super::receive::receive_at_once;
use super::waiting::{ForText, Taken, Waiting, stored_by};
use crate::app_error::AppError;
use crate::http::AnswerBy;
use crate::{ApiError, AppState};

/// Files that are all there and on no page yet, each with its place among those of its text.
#[derive(Debug, Default)]
pub(crate) struct Ahead(Vec<(u8, Taken)>);

impl Ahead {
    pub(crate) fn files(&self) -> impl Iterator<Item = StoredFile> {
        self.0.iter().map(|(_, it)| it.file().clone())
    }

    /// For the transaction that puts them on a page: see [`Ahead::stored_by`].
    pub(crate) fn waits(&self) -> Vec<Arc<WaitsForPage>> {
        self.0.iter().map(|(_, it)| it.waits()).collect()
    }

    /// Waits for `storing`, which puts all of them on the page that it makes. If it says for sure that it has not, they are
    /// there for the next request.
    pub(crate) async fn stored_by<T>(
        self,
        storing: impl Future<Output = Result<T, DbError>>,
    ) -> Result<T, DbError> {
        stored_by(self.0.into_iter().map(|(_, it)| it).collect(), storing).await
    }

    /// Puts them on `page`, one after the other. `files` are all that the text has, also those that were there before.
    pub(crate) async fn put_on(
        self,
        state: &AppState,
        page: &PageAccess,
        files: &[StoredFile],
    ) -> Result<(), AppError> {
        for (number, file) in self.0 {
            let waits = file.waits();
            let storing = state.db().put_as_step(page, step(page, number), &waits);
            if let Err(error) = stored_by(vec![file], storing).await {
                let done = files.iter().take(number.into()).cloned().collect();
                let error = of_file(number)(error.into());
                return Err(not_shown(state, page.scope(), done, error));
            }
        }
        Ok(())
    }
}

/// What the file with this number is called as a step before the change that `page` was let in for.
fn step(page: &PageAccess, number: u8) -> Option<StepName> {
    let change = page.scope().change();
    change.map(|change| change.step(StepNumber(number)))
}

/// Those of the `most` files of a text that the same request has put on `page` before. They are stored in their order, so these
/// are the first ones.
pub(crate) async fn stored_before(
    state: &AppState,
    page: &PageAccess,
    most: usize,
) -> Result<Vec<StoredFile>, AppError> {
    let mut stored = Vec::new();
    for step in (0..).map_while(|number| step(page, number)).take(most) {
        let Some(file) = state.db().stored_as_step(page, step).await? else {
            break;
        };
        stored.push(file);
    }
    Ok(stored)
}

/// Gets `files`, but for the first ones that are `there` already, for a text that `scope` is about to write, and may.
pub(crate) async fn bring(
    state: &AppState,
    scope: &Scope,
    (files, there): (Vec<NewFile>, usize),
    by: AnswerBy,
) -> Result<Ahead, AppError> {
    let mut files = (0..).zip(files);
    // Those that are there count too: the next one with the same address is the second one, as it was the first time.
    let before = files.by_ref().take(there);
    let before = before.filter_map(|(_, file)| match file {
        NewFile::Content { .. } => None,
        NewFile::Web { url, name } => FromWeb::read(state, &url, name).ok(),
    });
    let mut asked: Vec<_> = before.map(|from| from.asked()).collect();
    let (mut on_web, mut along) = (Vec::new(), Vec::new());
    for (number, file) in files {
        match file {
            NewFile::Content { content, name } => along.push((number, content, name)),
            NewFile::Web { url, name } => {
                let from = FromWeb::read(state, &url, name).map_err(of_file(number))?;
                let equal = asked.iter().filter(|it| **it == from.asked());
                let which = ForText(equal.count());
                asked.push(from.asked());
                on_web.push(OnWeb {
                    number,
                    from,
                    which,
                });
            }
        }
    }
    let mut all = fetched(state, scope, &on_web, by).await?;
    for (number, content, name) in along {
        let file = taken_in(state, scope, content, name).await;
        all.push((number, file.map_err(of_file(number))?));
    }
    all.sort_by_key(|(number, _)| *number);
    Ok(Ahead(all))
}

/// What is wrong with one of them.
fn of_file(number: u8) -> impl Fn(AppError) -> AppError {
    move |error| AppError::OfFile {
        number,
        error: Box::new(error),
    }
}

/// One that came with the request. Its bytes are in memory, so it needs no turn among those that somebody still sends.
async fn taken_in(
    state: &AppState,
    scope: &Scope,
    content: FileContent,
    name: FileName,
) -> Result<Taken, AppError> {
    let bytes = content.into_bytes();
    let size = Announced::Bytes(bytes.len() as u64);
    let begin = state.db().begin_ahead(scope, name, size);
    let (upload, stored) = receive_at_once(state, (size, bytes.into()), begin).await?;
    let file = state.db().finish_ahead(upload, stored).await?;
    Ok(Taken::of_its_sender(file))
}

/// One that another server sends.
struct OnWeb {
    number: u8,
    from: FromWeb,
    which: ForText,
}

impl OnWeb {
    /// Has it fetched, or finds the fetch that the same caller has asked for before.
    fn ask(&self, state: &AppState, scope: &Scope) -> Result<Arc<Fetch<(), Waiting>>, AppError> {
        let wanted = Wanted::by(scope, self.which, self.from.asked());
        let coming = &state.files().for_texts;
        coming.ask((wanted, ()), state.sockets(), |()| {
            state.limits().fetch(scope.user_id())?;
            let (state, scope, from) = (state.clone(), scope.clone(), self.from.clone());
            Ok(async move {
                let arriving = from.arriving(&state, scope.user_id(), |name, size| {
                    state.db().begin_ahead(&scope, name, size)
                });
                let (upload, stored) = arriving.await?;
                let file = state.db().finish_ahead(upload, stored).await?;
                Ok(Waiting::keep(&state, file))
            })
        })
    }

    /// `None`: it is still coming when nobody waits any longer.
    async fn has_come(
        &self,
        waits: &Waits,
        fetch: Arc<Fetch<(), Waiting>>,
    ) -> Result<Option<Waiting>, AppError> {
        match waits.told(&fetch).await {
            None => Ok(None),
            Some(Ok(file)) => {
                file.is_asked_for();
                Ok(Some(file))
            }
            Some(Err(why)) => {
                fetch.mark_heard();
                Err(of_file(self.number)(AppError::Told(why)))
            }
        }
    }
}

/// Waits until all of these have come, and only then takes them: until then each is there for whoever asks, so that a request
/// which gives up finds all that have come the next time.
async fn fetched(
    state: &AppState,
    scope: &Scope,
    files: &[OnWeb],
    by: AnswerBy,
) -> Result<Vec<(u8, Taken)>, AppError> {
    let until = by.leaves(AFTER_THE_FILES);
    let waits = state.files().patience.begin(scope.user_id(), until);
    loop {
        let asked = files.iter().map(|it| {
            let fetch = it.ask(state, scope).map_err(of_file(it.number))?;
            Ok(it.has_come(&waits, fetch))
        });
        let asked = asked.collect::<Result<Vec<_>, AppError>>()?;
        let come = files.iter().zip(try_join_all(asked).await?);
        let come = come.map(|(it, file)| {
            file.ok_or_else(|| of_file(it.number)(AppError::Told(ApiError::still_fetching())))
        });
        let come = come.collect::<Result<Vec<_>, AppError>>()?;
        let take = || {
            let taken = files
                .iter()
                .zip(&come)
                .map(|(it, file)| Some((it.number, file.take()?)));
            taken.collect::<Option<Vec<_>>>()
        };
        if let Some(taken) = state.files().for_texts.while_nobody_asks(take) {
            return Ok(taken);
        }
        // Another text has got one of them, which is written at the same time. A file is on one page, so this one needs its own.
    }
}
