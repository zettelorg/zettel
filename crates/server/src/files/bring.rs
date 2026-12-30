//! Files that come with a text: a request that writes on a page, or makes one, brings them along, and its text shows them.
//!
//! They come first, and then whoever has asked for them here writes the text. All that are to be fetched come together, and the
//! request waits once, for all of them (`patience.rs`). If one of them does not come, or not in time, nothing is written, and
//! whoever asked hears which. The others stay where they are: the same request finds them, and so does one without the file that
//! was wrong. Files that were sent along are stored after that, so that a request which has to be sent again for a slow file
//! does not store them twice.
//!
//! - **On a page that is there** ([`bring_onto`]) each of them is a step before the change, which has a name of its own
//!   (`Upload::before_the_change`). Whatever ends between the steps, the request under the same name finds those that are done.
//! - **For a page that is not made** ([`bring_ahead`]) none of them is stored for good. They are in the transaction that makes the
//!   page, and if that never comes, nothing of them is left (`waiting.rs`).

use std::sync::Arc;

use axum::body::Body as Bytes;
use futures_util::future::try_join_all;
use zettel_api::{FileContent, FileName, NewFile, StoredFile};
use zettel_db::files::WaitsForPage;
use zettel_db::{NamedChange, PageAccess, Scope, StepName, StepNumber};

use super::coming::{Fetch, Wanted};
use super::fetch::FromWeb;
use super::patience::{Longest, Waits};
use super::put::as_step;
use super::receive::receive;
use super::waiting::{ForNewPage, Taken, Waiting};
use crate::app_error::AppError;
use crate::{ApiError, AppState};

/// What a file was sent as, for whoever hears that something is wrong with it.
const URL: &str = "url";
const CONTENT: &str = "content";

/// The files of a text on the page that is to show them, in the order in which they were sent.
#[derive(Debug, Default)]
pub(crate) struct Brought(Vec<OnItsPage>);

#[derive(Debug)]
struct OnItsPage {
    file: StoredFile,
    /// `None`: it was sent along.
    fetch: Option<Arc<ForText>>,
}

type ForText = Fetch<StepName, StoredFile>;

impl Brought {
    pub(crate) fn files(&self) -> Vec<StoredFile> {
        self.0.iter().map(|it| it.file.clone()).collect()
    }

    /// Says that the text is written, with these files in it. Until then the same request finds those that were fetched, and
    /// from then on it asks for others.
    pub(crate) fn are_shown(&self) {
        for fetch in self.0.iter().filter_map(|it| it.fetch.as_ref()) {
            fetch.mark_heard();
        }
    }
}

/// The files for a page that is not made yet, in the order in which they were sent.
#[derive(Debug, Default)]
pub(crate) struct Ahead(Vec<Taken>);

impl Ahead {
    pub(crate) fn files(&self) -> Vec<StoredFile> {
        self.0.iter().map(|it| it.file().clone()).collect()
    }

    /// For the transaction that makes the page.
    pub(crate) fn for_good(self) -> Vec<Arc<WaitsForPage>> {
        self.0.into_iter().map(Taken::for_good).collect()
    }
}

/// Puts `files` on `page`, whose text is to show them. The caller has been let in there for a change that was not made before.
pub(crate) async fn bring_onto(
    state: &AppState,
    page: &PageAccess,
    files: Vec<NewFile>,
) -> Result<Brought, AppError> {
    let page = ThePage { state, page };
    Ok(Brought(bring(&page, files).await?))
}

/// Gets `files` for a page that `scope` is about to make, and may.
pub(crate) async fn bring_ahead(
    state: &AppState,
    scope: &Scope,
    files: Vec<NewFile>,
) -> Result<Ahead, AppError> {
    let page = NoPageYet { state, scope };
    Ok(Ahead(bring(&page, files).await?))
}

/// One of the files, once it is asked for.
enum Begun<W, F> {
    OnItsWay(W),
    Come(Come<F>),
}

/// One of them, when nobody waits for another server any more.
enum Come<F> {
    Here(F),
    /// It came with the request, and is stored last.
    Along(FileContent, FileName),
}

/// Where files go. Their numbers count from 0, as in the text.
trait Goes: Sync {
    /// One that another server sends.
    type OnItsWay: Send;
    type File: Send;

    fn who(&self) -> (&AppState, &Scope);

    fn fetch(&self, number: u8, from: FromWeb) -> Result<Self::OnItsWay, AppError>;

    /// `None`: it is still coming when nobody waits any longer.
    fn has_come(
        &self,
        waits: &Waits,
        file: Self::OnItsWay,
    ) -> impl Future<Output = Result<Option<Self::File>, AppError>> + Send;

    fn store(
        &self,
        number: u8,
        file: (FileContent, FileName),
    ) -> impl Future<Output = Result<Self::File, AppError>> + Send;
}

async fn bring<G: Goes>(to: &G, files: Vec<NewFile>) -> Result<Vec<G::File>, AppError> {
    let (state, scope) = to.who();
    let begin = |(number, file)| match file {
        NewFile::Content { content, name } => Ok(Begun::Come(Come::Along(content, name))),
        NewFile::Web { url, name } => {
            let from = FromWeb::read(state, &url, name);
            let begun = from.and_then(|from| to.fetch(number, from));
            begun.map(Begun::OnItsWay).map_err(of_file(number, URL))
        }
    };
    let begun = (0..).zip(files).map(begin);
    let begun = begun.collect::<Result<Vec<_>, _>>()?;
    let waits = state
        .files()
        .patience
        .begin(scope.user_id(), Longest::ForAText);
    let patient = &waits;
    let come = (0..).zip(begun).map(|(number, file)| async move {
        match file {
            Begun::Come(come) => Ok(Some(come)),
            Begun::OnItsWay(file) => {
                let come = to.has_come(patient, file).await;
                let come = come.map_err(of_file(number, URL))?;
                Ok::<_, AppError>(come.map(Come::Here))
            }
        }
    });
    let come: Option<Vec<_>> = try_join_all(come).await?.into_iter().collect();
    let come = come.ok_or_else(|| AppError::Told(ApiError::files_still_coming()))?;
    // Somebody else of the account may wait now.
    drop(waits);
    let mut all = Vec::with_capacity(come.len());
    // One after the other: an account has few places for what it sends.
    for (number, file) in (0..).zip(come) {
        all.push(match file {
            Come::Here(file) => file,
            Come::Along(content, name) => {
                let stored = to.store(number, (content, name)).await;
                stored.map_err(of_file(number, CONTENT))?
            }
        });
    }
    Ok(all)
}

fn of_file(number: u8, field: &'static str) -> impl Fn(AppError) -> AppError {
    move |error| AppError::OfFile {
        number: number.into(),
        field,
        error: Box::new(error),
    }
}

/// A page that is there.
struct ThePage<'a> {
    state: &'a AppState,
    page: &'a PageAccess,
}

impl Goes for ThePage<'_> {
    type OnItsWay = Arc<ForText>;
    type File = OnItsPage;

    fn who(&self) -> (&AppState, &Scope) {
        (self.state, self.page.scope())
    }

    fn fetch(&self, number: u8, from: FromWeb) -> Result<Arc<ForText>, AppError> {
        let (state, scope) = self.who();
        let wanted = Wanted::by(scope, self.page.page_id(), from.asked());
        let change = scope.change().unwrap_or_else(NamedChange::generate);
        let own = change.step(StepNumber(number));
        let coming = &state.files().for_texts;
        coming.ask((wanted, own), state.sockets(), |step| {
            state.limits().fetch(scope.user_id())?;
            let (state, page) = (state.clone(), self.page.clone());
            Ok(async move {
                let user = page.scope().user_id();
                let arriving = from.arriving(&state, user, |name, size| {
                    state.db().begin_upload(&page, name, size)
                });
                as_step(&state, &page, Some(step), arriving).await
            })
        })
    }

    async fn has_come(
        &self,
        waits: &Waits,
        fetch: Arc<ForText>,
    ) -> Result<Option<OnItsPage>, AppError> {
        match waits.told(&fetch).await {
            None => Ok(None),
            Some(Ok(file)) => Ok(Some(OnItsPage {
                file,
                fetch: Some(fetch),
            })),
            Some(Err(why)) => {
                fetch.mark_heard();
                Err(AppError::Told(why))
            }
        }
    }

    async fn store(
        &self,
        number: u8,
        (content, name): (FileContent, FileName),
    ) -> Result<OnItsPage, AppError> {
        let (state, scope) = self.who();
        let step = scope.change();
        let step = step.map(|change| change.step(StepNumber(number)));
        let (size, bytes) = sized(content);
        let begin = state.db().begin_upload(self.page, name, size);
        let arriving = receive(state, scope.user_id(), (size, bytes), begin);
        let file = as_step(state, self.page, step, arriving).await?;
        Ok(OnItsPage { file, fetch: None })
    }
}

/// A page that is to be made.
struct NoPageYet<'a> {
    state: &'a AppState,
    scope: &'a Scope,
}

impl Goes for NoPageYet<'_> {
    type OnItsWay = (FromWeb, Arc<Fetch<(), Waiting>>);
    type File = Taken;

    fn who(&self) -> (&AppState, &Scope) {
        (self.state, self.scope)
    }

    fn fetch(&self, _: u8, from: FromWeb) -> Result<Self::OnItsWay, AppError> {
        let (state, scope) = self.who();
        let wanted = Wanted::by(scope, ForNewPage, from.asked());
        let coming = &state.files().for_new_pages;
        let again = from.clone();
        let fetch = coming.ask((wanted, ()), state.sockets(), |()| {
            state.limits().fetch(scope.user_id())?;
            let (state, scope) = (state.clone(), scope.clone());
            Ok(async move {
                let user = scope.user_id();
                let arriving = from.arriving(&state, user, |name, size| {
                    state.db().begin_ahead(&scope, name, size)
                });
                let (file, stored) = arriving.await?;
                let file = state.db().finish_ahead(file, stored).await?;
                Ok(Waiting::keep(&state, file))
            })
        })?;
        Ok((again, fetch))
    }

    async fn has_come(
        &self,
        waits: &Waits,
        (from, mut fetch): Self::OnItsWay,
    ) -> Result<Option<Taken>, AppError> {
        loop {
            match waits.told(&fetch).await {
                None => return Ok(None),
                Some(Ok(file)) => {
                    if let Some(file) = file.take() {
                        return Ok(Some(file));
                    }
                    // Another page has got it, which is made at the same time. A file is on one page, so this one needs its own.
                    (_, fetch) = self.fetch(0, from.clone())?;
                }
                Some(Err(why)) => {
                    fetch.mark_heard();
                    return Err(AppError::Told(why));
                }
            }
        }
    }

    async fn store(
        &self,
        _: u8,
        (content, name): (FileContent, FileName),
    ) -> Result<Taken, AppError> {
        let (state, scope) = self.who();
        let (size, bytes) = sized(content);
        let begin = state.db().begin_ahead(scope, name, size);
        let (file, stored) = receive(state, scope.user_id(), (size, bytes), begin).await?;
        let file = state.db().finish_ahead(file, stored).await?;
        Ok(Taken::of_its_sender(file))
    }
}

/// The bytes as the body of an upload.
fn sized(content: FileContent) -> (u64, Bytes) {
    let bytes = content.into_bytes();
    (bytes.len() as u64, bytes.into())
}
