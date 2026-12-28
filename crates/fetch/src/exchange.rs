//! One request on one connection, and its answer.

use std::future::poll_fn;
use std::pin::{Pin, pin};
use std::time::Duration;

use hyper::body::{Body as _, Incoming};
use hyper::client::conn::http1;
use hyper::header::{self, HeaderMap, HeaderName, HeaderValue};
use hyper::rt::{Read, Write};
use hyper::{Request, Response, StatusCode};
use url::Url;

use crate::Failure;
use crate::fetcher::Meter;

/// The one name under which this server asks, whoever it asks for. It does not say which server it is.
const NAME: HeaderValue = HeaderValue::from_static("Zettel link preview");

/// How much the head of an answer may take.
const HEAD_BYTES: usize = 64 * 1024;
const HEADERS: usize = 100;

/// How long to wait for more of an answer.
pub(crate) const SILENCE: Duration = Duration::from_secs(5);

/// What is asked for.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Wish {
    pub(crate) accept: &'static str,
    /// The most bytes of the answer.
    pub(crate) most: usize,
    /// Whether what has come so far is all that is needed. It is asked after each piece, with how much of it is new.
    pub(crate) is_enough: fn(&[u8], usize) -> bool,
}

/// What came of it.
#[derive(Debug)]
pub(crate) enum Answer {
    Found {
        headers: HeaderMap,
        body: Vec<u8>,
    },
    /// It is somewhere else.
    Elsewhere(Url),
}

/// Asks for `url` on a connection that is open.
pub(crate) async fn ask<S>(
    stream: S,
    url: &Url,
    wish: Wish,
    meter: &Meter,
) -> Result<Answer, Failure>
where
    S: Read + Write + Unpin + Send + 'static,
{
    let request = request(url, wish)?;
    let mut line = http1::Builder::new();
    line.max_buf_size(HEAD_BYTES).max_headers(HEADERS);
    let (mut sender, line) = line.handshake(stream).await.map_err(broken)?;
    let mut asking = pin!(async {
        let response = sender.send_request(request).await.map_err(broken)?;
        read(url, response, wish, meter).await
    });
    // The connection does nothing by itself, and is not to go on when nobody waits for it: no task has it.
    tokio::select! {
        answer = &mut asking => return answer,
        _closed = line => {}
    }
    // What has arrived before it was closed can still be read.
    asking.await
}

/// Not what the library says: that may have the address in it.
fn broken(_: hyper::Error) -> Failure {
    Failure::NotReached
}

fn request(url: &Url, wish: Wish) -> Result<Request<String>, Failure> {
    let path = &url[url::Position::BeforePath..url::Position::AfterQuery];
    // With the port, if it is not the usual one, and without a name and a password.
    let host = &url[url::Position::BeforeHost..url::Position::AfterPort];
    let request = Request::get(path)
        .header(header::HOST, host)
        .header(header::USER_AGENT, NAME)
        .header(header::ACCEPT, wish.accept)
        // A few bytes could become very many.
        .header(header::ACCEPT_ENCODING, "identity")
        .header(header::CONNECTION, "close");
    request
        .body(String::new())
        .map_err(|_odd| Failure::Unsuitable)
}

async fn read(
    url: &Url,
    response: Response<Incoming>,
    wish: Wish,
    meter: &Meter,
) -> Result<Answer, Failure> {
    let (parts, mut body) = response.into_parts();
    if let Some(next) = sent_on(url, parts.status, &parts.headers)? {
        return Ok(Answer::Elsewhere(next));
    }
    if parts.status != StatusCode::OK || is_packed(&parts.headers) {
        return Err(Failure::NotThere);
    }
    let mut bytes = Vec::new();
    loop {
        let frame = poll_fn(|context| Pin::new(&mut body).poll_frame(context));
        let frame = tokio::time::timeout(SILENCE, frame).await;
        let Some(frame) = frame.map_err(|_elapsed| Failure::TooSlow)? else {
            break;
        };
        let Ok(piece) = frame.map_err(broken)?.into_data() else {
            continue;
        };
        meter.add(piece.len());
        if bytes.len() + piece.len() > wish.most {
            return Err(Failure::TooLarge);
        }
        bytes.extend_from_slice(&piece);
        if (wish.is_enough)(&bytes, piece.len()) {
            break;
        }
    }
    Ok(Answer::Found {
        headers: parts.headers,
        body: bytes,
    })
}

fn sent_on(url: &Url, status: StatusCode, headers: &HeaderMap) -> Result<Option<Url>, Failure> {
    let is_sent_on = matches!(
        status,
        StatusCode::MOVED_PERMANENTLY
            | StatusCode::FOUND
            | StatusCode::SEE_OTHER
            | StatusCode::TEMPORARY_REDIRECT
            | StatusCode::PERMANENT_REDIRECT
    );
    if !is_sent_on {
        return Ok(None);
    }
    let to = text(headers, &header::LOCATION).ok_or(Failure::NotThere)?;
    let to = url.join(to).ok().ok_or(Failure::Unsuitable)?;
    Ok(Some(to))
}

fn is_packed(headers: &HeaderMap) -> bool {
    text(headers, &header::CONTENT_ENCODING).is_some_and(|it| !it.eq_ignore_ascii_case("identity"))
}

/// The value of a header, if it is there and is UTF-8.
pub(crate) fn text<'a>(headers: &'a HeaderMap, name: &HeaderName) -> Option<&'a str> {
    std::str::from_utf8(headers.get(name)?.as_bytes()).ok()
}
