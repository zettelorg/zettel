//! The answer to somebody who may have a file, whoever they are.

use axum::body::Body;
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::{HeaderMap, Method, header};
use axum::response::{IntoResponse as _, Response};
use std::convert::Infallible;
use zettel_api::FileDisposition;
use zettel_db::Db;
use zettel_db::files::FileOnPage;

use super::FileTurn;
use super::download::{Download, Reader};
use super::serve::serve;
use crate::app_error::AppError;

/// What a request says about the part of the file that it wants. Everybody else who sent one is told by it
/// neither more nor less than whoever is signed in.
#[derive(Debug)]
pub(crate) struct Asked {
    headers: HeaderMap,
    is_for_headers: bool,
}

impl<S: Sync> FromRequestParts<S> for Asked {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Infallible> {
        let mut headers = parts.headers.clone();
        let is_for_headers = parts.method == Method::HEAD;
        if is_for_headers {
            // It is about the whole file.
            headers.remove(header::RANGE);
        }
        Ok(Self {
            headers,
            is_for_headers,
        })
    }
}

/// Gives `file` to `reader`, who may read it now. `turn` is asked for only if there are bytes to send.
pub(crate) async fn answer(
    db: &Db,
    (reader, file): (Reader, FileOnPage),
    asked: &Asked,
    disposition: Option<FileDisposition>,
    turn: impl Future<Output = Result<FileTurn, AppError>>,
) -> Result<Response, AppError> {
    let disposition = disposition.unwrap_or(FileDisposition::Attachment);
    let served = serve(&file, disposition, &asked.headers)?;
    let body = match served.bytes {
        Some(range) if !asked.is_for_headers => {
            Download::new(db, reader, &file, range, turn.await?).body()
        }
        Some(_) | None => Body::empty(),
    };
    Ok((served.status, served.headers, body).into_response())
}
