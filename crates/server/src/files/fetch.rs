//! Putting a file on a page that this server fetches from the web itself, for whoever knows its address and does not have
//! its bytes: an AI client above all, which would have to write out every one of them.
//!
//! Where the server goes is said by the rules for previews of links and by nothing else (`zettel_fetch::Fetcher`,
//! `ZETTEL_LINK_PREVIEWS…`). Unlike for a preview, whoever asks hears why nothing came, and gets the whole file: both are
//! what they need to go on. So a list of addresses in the server's own network opens more here than there, and the
//! documentation of the list says so.
//!
//! **Nobody waits for the other server but whoever asked.** The place among the requests of the account is given back
//! before, and nothing holds a connection to the database. A turn among the uploads is taken once the answer has begun, so
//! a server that says nothing keeps nobody from uploading. From then on the bytes have to come as fast as those of an
//! upload, and go the same way.

use axum::Json;
use axum::body::Body as Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use futures_util::stream;
use url::Url;
use zettel_api::{ApiErrorCode, FetchFile, FileName, PageId, UploadedFile, WorkspaceId};
use zettel_db::files::{Announced, Stored, Upload};
use zettel_db::{DbError, PageAccess, Refusal};
use zettel_fetch::{Download, Failure, Fetcher};

use super::name::{named_by, named_in};
use super::put::{Showing, put};
use super::receive::{receive, stopping};
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams, Place};
use crate::pages::PagePath;
use crate::{ApiError, AppState};

/// The field that every failure to fetch something is about.
const URL: &str = "url";

/// Fetches a file from the web and puts it on a page.
///
/// The server gets it from `url` itself, of any kind and as large as an upload may be. It goes only to addresses that
/// anybody on the internet can reach, unless its admin has listed others. The page shows the file at its end with `show`, and
/// otherwise not before a block names it: `markdown` in the answer is the line for that. If the file is stored and the page
/// cannot show it, the error says why, and names the file and the line. It goes on when nobody waits for the answer any more.
/// `bad_request`: nothing came from the address, and `message` says why, or it came too slowly. `payload_too_large`: the file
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
    place: Place,
    Body(FetchFile { url, name, show }): Body<FetchFile>,
) -> Result<(StatusCode, Json<UploadedFile>), AppError> {
    let page = state.db().text_to_change(&scope, page_id).await?;
    // The other server need not be asked again for what is done.
    state.db().is_new_edit(&scope).await?;
    let Some(fetcher) = state.fetcher().cloned() else {
        let message = "this server fetches nothing from the web: its admin has turned that off";
        return Err(AppError::refused(ApiErrorCode::Forbidden, message));
    };
    state.limits().fetch(scope.user_id())?;
    // What is no address to a browser is none here.
    let Ok(url) = Url::parse(url.as_str()) else {
        return Err(why_not(Failure::Unsuitable));
    };
    // The file may take minutes, and so may the other server.
    place.give_back();
    // What waits for the last sockets when the server stops waits for this as well.
    let tasks = state.sockets().clone();
    let fetching = tasks.spawn(async move {
        let arriving = arriving(&state, &fetcher, &page, (url, name));
        put(&state, &page, Showing::of(show), arriving).await
    });
    let file = fetching.await;
    let file = file.map_err(|gone| AppError::Internal(gone.into()))??;
    Ok((StatusCode::CREATED, Json(file)))
}

/// Asks for the file, and stores what comes.
async fn arriving(
    state: &AppState,
    fetcher: &Fetcher,
    page: &PageAccess,
    (url, name): (Url, Option<FileName>),
) -> Result<(Upload, Stored), AppError> {
    let asked = fetcher.file(url.clone());
    let asked = state.shutdown().run_until_cancelled(asked).await;
    let download = asked.ok_or_else(stopping)?.map_err(why_not)?;
    let name = name.or_else(|| download.disposition().and_then(named_in));
    let name = name.or_else(|| named_by(&url, download.address()));
    let name = name.ok_or_else(|| {
        AppError::bad_request("neither the address nor its server says what the file is called")
            .about("name")
    })?;
    let announced = download.size().map_or(Announced::Unknown, Announced::Bytes);
    let begin = state.db().begin_upload(page, name, announced);
    let user = page.scope().user_id();
    receive(state, user, (announced, body(download)), begin)
        .await
        .map_err(about_the_address)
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
        | AppError::NotShown { .. }
        | AppError::Internal(_) => error,
    }
}

/// Why no file came, for whoever has to choose another address.
fn why_not(failure: Failure) -> AppError {
    let message = match failure {
        Failure::NotAllowed => {
            "this server does not fetch from there: the address leads into a private network, or its admin has closed it"
        }
        Failure::Unsuitable => {
            "this server does not fetch from such an address: it has to begin with `https://` and have the usual port. Its \
             admin can allow others"
        }
        Failure::NoSuchName => {
            "no server has the name in this address: look whether it is spelled right"
        }
        Failure::NotReached => "nothing answers at this address",
        Failure::NotTrusted => {
            "the server at this address cannot prove that it is the one with this name: its certificate is not trusted"
        }
        Failure::Answered(status) => return answered(status).about(URL),
        Failure::TooSlow => "the server at this address took too long to answer",
        Failure::TooLarge => return AppError::from(Refusal::FILE_TOO_LARGE).about(URL),
        Failure::TooManyRedirects => "this address leads from one to the next without an end",
        Failure::NotThere => "what the server at this address sends cannot be taken as a file",
        Failure::OwnAddressUnknown => {
            // Nothing about the address or who asked: an admin has to look at the machine.
            tracing::warn!(
                "this machine could not say which address it would connect from, so nothing was fetched"
            );
            let message = "this server cannot tell which addresses are its own, so it fetches nothing at the moment";
            return AppError::refused(ApiErrorCode::Unavailable, message);
        }
    };
    AppError::bad_request(message).about(URL)
}

fn answered(status: u16) -> AppError {
    let hint = match status {
        401 | 403 => ": this file is not for everybody, and this server cannot sign in there",
        404 | 410 => ": there is no such file",
        _ => "",
    };
    AppError::bad_request(format!(
        "the server at this address answered with {status}{hint}"
    ))
}
