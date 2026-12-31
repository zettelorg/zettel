//! Putting a file on a page that this server fetches from the web itself, for whoever knows its address and does not have
//! its bytes: an AI client above all, which would have to write out every one of them.
//!
//! Where the server goes is said by the rules for previews of links and by nothing else (`zettel_fetch::Fetcher`,
//! `ZETTEL_LINK_PREVIEWS…`). Unlike for a preview, whoever asks hears why nothing came, and gets the whole file: both are
//! what they need to go on. So a list of addresses in the server's own network opens more here than there, and the
//! documentation of the list says so.
//!
//! **It is a task, and nobody waits for the other server for long.** Whoever asks is told after some seconds that the file is
//! still coming, and waits for the same one if they ask again (`coming.rs`). Nothing holds a connection to the database
//! meanwhile. A fetch has a turn of its own kind before it asks the other server (`FETCHES`): so no answer lies there while
//! its fetch waits for a turn, and nobody's uploads wait for a server that is slow. The answer has to begin in time, and then
//! the bytes have to come as fast as those of an upload, and go the same way.

use std::sync::Arc;

use axum::Json;
use axum::body::Body as Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use futures_util::stream;
use url::Url;
use zettel_api::{
    ApiErrorCode, FetchFile, FileName, PageId, UploadedFile, UserId, WebLink, WorkspaceId,
};
use zettel_db::files::{Announced, Stored, Upload};
use zettel_db::{DbError, NamedChange, PageAccess, Refusal, Scope};
use zettel_doc::markdown::uploaded;
use zettel_doc::media::MediaType;
use zettel_fetch::{Download, Failure, Fetcher, Length};

use super::coming::{Fetch, Wanted};
use super::name::{named_by, named_in};
use super::patience::AFTER_A_FILE;
use super::put::{Showing, put};
use super::receive::{receive_at_once, stopping};
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::content::may_show;
use crate::error::Refusals;
use crate::http::{AnswerBy, Body, PathParams};
use crate::pages::PagePath;
use crate::{ApiError, AppState};

/// The field that every failure to fetch something is about.
const URL: &str = "url";

/// Fetches a file from the web and puts it on a page.
///
/// The server gets it from `url` itself, of any kind and as large as an upload may be. It goes only to addresses that
/// anybody on the internet can reach, unless its admin has listed others. The page shows the file at its end with `show`, and
/// otherwise not before a block names it: `markdown` in the answer is the line for that. If the file is stored and the page
/// cannot show it, the error says why, and names the file and the line.
/// `still_fetching`: the file has not come yet, and this server goes on with it. The same request, also with another
/// `Change-Key`, waits for it, and gets no second one. Of several that one account waits for, only one is waited for up to 25
/// seconds, and the others for a moment.
/// `bad_request`: nothing came from the address, or a web page instead of a file, and `message` says why, or it came too slowly. `payload_too_large`: the file
/// is larger than this server takes. `quota_exceeded`: the workspace has no room for it. `forbidden`: also when this server
/// fetches nothing. `page_trashed`: the page is in the trash. `conflict`: the page has 2,000 files already.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/files/fetch",
    tag = "files",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("add")),
        ("x-level" = json!("edit")),
        ("x-in-space" = json!(true)),
        ("x-mcp" = json!("off")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    request_body = FetchFile,
    responses(
        (status = 201, description = "The file", body = UploadedFile),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn fetch_file(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    by: AnswerBy,
    Body(wanted): Body<FetchFile>,
) -> Result<(StatusCode, Json<UploadedFile>), ApiError> {
    let page = let_in(&state, &scope, page_id, Showing::of(wanted.show)).await?;
    let fetch = ask(&state, &page, wanted)?;
    let patience = &state.files().patience;
    let waits = patience.begin(scope.user_id(), by.leaves(AFTER_A_FILE));
    let told = waits.told(&fetch).await;
    let told = told.ok_or_else(ApiError::still_fetching)?;
    let is_another = scope.change().is_some_and(|own| own != fetch.name());
    if let Ok(file) = &told
        && is_another
    {
        made_as_well(&state, &page, file).await;
    }
    fetch.mark_heard();
    Ok((StatusCode::CREATED, Json(told?)))
}

/// The page, for somebody who may put a file there, unless this request has done so before: the other server need not be
/// asked again for what is done.
async fn let_in(
    state: &AppState,
    scope: &Scope,
    page: PageId,
    showing: Showing,
) -> Result<PageAccess, AppError> {
    match showing {
        Showing::NotYet => {
            let page = state.db().text_to_change(scope, page).await?;
            state.db().is_new_edit(scope).await?;
            Ok(page)
        }
        Showing::AtTheEnd => may_show(state, scope, page).await,
    }
}

/// Has the file fetched, or finds the fetch that the same caller has asked for before.
fn ask(
    state: &AppState,
    page: &PageAccess,
    FetchFile { url, name, show }: FetchFile,
) -> Result<Arc<Fetch<NamedChange, UploadedFile>>, AppError> {
    let from = FromWeb::read(state, &url, name)?;
    let (scope, showing) = (page.scope(), Showing::of(show));
    let wanted = Wanted::by(scope, (page.page_id(), showing), from.asked());
    let own = scope.change().unwrap_or_else(NamedChange::generate);
    let coming = &state.files().coming;
    // What waits for the last sockets when the server stops waits for this as well.
    coming.ask((wanted, own), state.sockets(), |change| {
        state.limits().fetch(scope.user_id())?;
        let (state, page) = (state.clone(), page.clone().naming(change));
        Ok(async move {
            // It may be there, although nobody knew that when it was begun the last time. `put` looks for the other kind.
            if showing == Showing::NotYet
                && let Some(file) = state.db().stored_as_the_change(&page).await?
            {
                return Ok(uploaded(file));
            }
            let user = page.scope().user_id();
            let arriving = from.arriving(&state, user, |name, size| {
                state.db().begin_upload(&page, name, size)
            });
            put(&state, &page, showing, Box::pin(arriving)).await
        })
    })
}

/// Stores the name of a request that has got the file of a fetch with another name, so that it is `already_done` from now on,
/// like every change. The file is there whatever becomes of this, so the answer says so in any case.
async fn made_as_well(state: &AppState, page: &PageAccess, file: &UploadedFile) {
    match state.db().made_as_well(page, file.id).await {
        // This one was sent twice, and both have waited.
        Ok(()) | Err(DbError::Refused(Refusal::DONE_ALREADY)) => {}
        Err(error) => {
            tracing::warn!(error = ?anyhow::Error::from(error), "a request that shares a file has no name");
        }
    }
}

/// A file on the web, by an address that is one, on a server that fetches files.
#[derive(Debug, Clone)]
pub(super) struct FromWeb {
    fetcher: Fetcher,
    url: Url,
    name: Option<FileName>,
}

impl FromWeb {
    pub(super) fn read(
        state: &AppState,
        url: &WebLink,
        name: Option<FileName>,
    ) -> Result<Self, AppError> {
        let Some(fetcher) = state.fetcher().cloned() else {
            let message = "this server fetches nothing from the web: its admin has turned that off. Send the file itself, \
                           with the tool `upload_file` as `content`";
            return Err(AppError::refused(ApiErrorCode::Forbidden, message));
        };
        // What is no address to a browser is none here.
        let Ok(url) = Url::parse(url.as_str()) else {
            return Err(why_not(Failure::Unsuitable));
        };
        Ok(Self { fetcher, url, name })
    }

    /// What tells it from other files.
    pub(super) fn asked(&self) -> (Url, Option<FileName>) {
        (self.url.clone(), self.name.clone())
    }

    /// Asks for the file, and stores what comes where `begin` takes room for it.
    pub(super) async fn arriving<To, Room>(
        self,
        state: &AppState,
        user: UserId,
        begin: impl FnOnce(FileName, Announced) -> Room,
    ) -> Result<(Upload<To>, Stored), AppError>
    where
        To: Send + Sync,
        Room: Future<Output = Result<Upload<To>, DbError>>,
    {
        let Self { fetcher, url, name } = self;
        let asked = async {
            let turn = state.files().fetch(user).await;
            let turn = turn.map_err(never_begun)?;
            let download = fetcher.file(url.clone()).await.map_err(why_not)?;
            Ok::<_, AppError>((turn, download))
        };
        let asked = state.shutdown().run_until_cancelled(asked).await;
        let (_turn, download) = asked.ok_or_else(stopping)??;
        let name = name.or_else(|| download.disposition().and_then(named_in));
        let name = name.or_else(|| named_by(&url, download.address()));
        let name = name.ok_or_else(|| {
            let message = "neither the address nor its server says what the file is called";
            AppError::bad_request("name", message)
        })?;
        let announced = match download.length() {
            Length::Said(bytes) => Announced::Bytes(bytes),
            Length::Unsaid => Announced::Unknown,
        };
        let looks_like_a_page = download.kind().is_some_and(is_html) && !is_called_a_page(&name);
        let begin = begin(name, announced);
        let received = receive_at_once(state, (announced, body(download)), begin).await;
        let (begun, stored) = received.map_err(about_the_address)?;
        // The bytes of a picture say what it is, whatever its server calls it.
        if looks_like_a_page && stored.media == MediaType::Unknown {
            let message = "this is a web page, not the file: use the address of the file itself";
            return Err(AppError::bad_request(URL, message));
        }
        Ok((begun, stored))
    }
}

/// What to say when it never was the turn of a file. Whoever hears it may have asked once, half an hour ago.
fn never_begun(missed: AppError) -> AppError {
    tracing::info!(%missed, "a file was not fetched, because others took too long");
    let message = "other files that you have asked for took too long, so this one was never begun: send the same request \
                   again later";
    AppError::refused(ApiErrorCode::RateLimited, message)
}

/// Whether a `Content-Type` says that this is a page of the web.
fn is_html(kind: &str) -> bool {
    let kind = kind.split(';').next().unwrap_or_default();
    kind.trim().eq_ignore_ascii_case("text/html")
}

/// Whether whoever calls a file so wants a page of the web. An address that ends in the name of a picture often leads to a
/// page that shows it.
fn is_called_a_page(name: &FileName) -> bool {
    let ending = name.as_str().rsplit_once('.').map(|(_, ending)| ending);
    ending.is_some_and(|it| {
        ["html", "htm"]
            .iter()
            .any(|page| it.eq_ignore_ascii_case(page))
    })
}

/// The bytes as a request would bring them, so that they are taken in, held to a speed, looked at and stored by the same
/// code.
fn body(download: Download) -> Bytes {
    Bytes::from_stream(stream::try_unfold(download, |mut download| async move {
        let piece = download.next().await?;
        Ok::<_, Failure>(piece.map(|piece| (piece, download)))
    }))
}

/// What is wrong with the file itself is about its address: whoever asked can only choose another one.
fn about_the_address(error: AppError) -> AppError {
    match error {
        AppError::BadRequest { .. }
        | AppError::Database(DbError::Refused(Refusal::FILE_TOO_LARGE)) => error.about(URL),
        AppError::Database(_)
        | AppError::RateLimited { .. }
        | AppError::PageBusy
        | AppError::SearchUnavailable(_)
        | AppError::Within { .. }
        | AppError::About { .. }
        | AppError::OfFile { .. }
        | AppError::NotShown { .. }
        | AppError::Told(_)
        | AppError::Internal(_) => error,
    }
}

/// Why no file came, for whoever has to choose another address.
fn why_not(failure: Failure) -> AppError {
    let message = match failure {
        // Both in the same words: which names there are inside the network of this server is nobody's to find out.
        Failure::NotAllowed | Failure::NoSuchName => {
            "there is nothing at this address that this server may fetch: look whether the name is spelled right. If it is, \
             the address leads into a private network, its admin has closed it, or whoever knows the name does not answer \
             at the moment"
        }
        Failure::Unsuitable => {
            "this server does not fetch from such an address: it has to begin with `https://` and have the usual port. Its \
             admin can allow others"
        }
        Failure::NotReached => "nothing answers at this address",
        Failure::NotTrusted => {
            "the server at this address cannot prove that it is the one with this name: its certificate is not trusted"
        }
        Failure::Answered(status) => return answered(status),
        Failure::TooSlow => "the server at this address took too long to answer",
        Failure::TooLarge => return AppError::from(Refusal::FILE_TOO_LARGE).about(URL),
        Failure::TooManyRedirects => "this address leads from one to the next without an end",
        Failure::NotThere => "what the server at this address sends cannot be taken as a file",
        Failure::EndUnknown => {
            "its server does not say where the file ends, so nobody could tell half of it from all of it"
        }
        Failure::OwnAddressUnknown => {
            // Nothing about the address or who asked: an admin has to look at the machine.
            tracing::warn!(
                "this machine could not say which address it would connect from, so nothing was fetched"
            );
            let message = "this server cannot tell which addresses are its own, so it fetches nothing at the moment";
            return AppError::refused(ApiErrorCode::Unavailable, message);
        }
    };
    AppError::bad_request(URL, message)
}

fn answered(status: u16) -> AppError {
    let hint = match status {
        401 | 403 => ": this file is not for everybody, and this server cannot sign in there",
        404 | 410 => ": there is no such file",
        _ => "",
    };
    let message = format!("the server at this address answered with {status}{hint}");
    AppError::bad_request(URL, message)
}
