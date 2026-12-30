//! One request on one connection, and its answer.

use std::future::poll_fn;
use std::pin::{Pin, pin};
use std::time::Duration;

use bytes::Bytes;
use hyper::body::{Body as _, Incoming};
use hyper::client::conn::http1;
use hyper::header::{self, HeaderMap, HeaderName, HeaderValue};
use hyper::rt::{Read, Write};
use hyper::{Request, StatusCode};
use url::Url;

use crate::Failure;
use crate::fetcher::Meter;

/// The one name under which this server asks, whoever it asks for. It does not say which server it is.
const NAME: HeaderValue = HeaderValue::from_static("Zettel link preview");

/// How much the head of an answer may take.
const HEAD_BYTES: usize = 64 * 1024;
const HEADERS: usize = 100;

/// How long to wait for more of an answer that is read into memory.
pub(crate) const SILENCE: Duration = Duration::from_secs(5);

/// What is done with an answer that is there. It is a part of the step: an answer that cannot be used is a step that came
/// to nothing.
pub(crate) trait Take: Send + Sync {
    type Taken: Send;

    /// What is asked for.
    fn accept(&self) -> &'static str;

    fn take(&self, coming: Coming) -> impl Future<Output = Result<Self::Taken, Failure>> + Send;
}

/// An answer that is read into memory.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Wish<'a> {
    pub(crate) accept: &'static str,
    /// The most bytes of the answer.
    pub(crate) most: usize,
    /// Whether what has come so far is all that is needed. It is asked after each piece, with how much of it is new.
    pub(crate) is_enough: fn(&[u8], usize) -> bool,
    pub(crate) meter: &'a Meter,
}

/// All of an answer that was needed.
#[derive(Debug)]
pub(crate) struct Whole {
    pub(crate) headers: HeaderMap,
    pub(crate) body: Vec<u8>,
}

impl Take for Wish<'_> {
    type Taken = Whole;

    fn accept(&self) -> &'static str {
        self.accept
    }

    async fn take(&self, mut coming: Coming) -> Result<Whole, Failure> {
        let mut body = Vec::new();
        loop {
            let piece = tokio::time::timeout(SILENCE, coming.next()).await;
            let Some(piece) = piece.map_err(|_elapsed| Failure::TooSlow)?? else {
                break;
            };
            self.meter.add(piece.len());
            if body.len() + piece.len() > self.most {
                return Err(Failure::TooLarge);
            }
            body.extend_from_slice(&piece);
            if (self.is_enough)(&body, piece.len()) {
                break;
            }
        }
        let headers = coming.headers;
        Ok(Whole { headers, body })
    }
}

/// What came of a request.
#[derive(Debug)]
pub(crate) enum Answer<T> {
    Found(T),
    /// It is somewhere else.
    Elsewhere(Url),
}

/// The connection. It does nothing by itself, and is not to go on when nobody waits for it: no task has it, and whoever
/// waits for the answer moves it.
type Moving = Pin<Box<dyn Future<Output = ()> + Send>>;

/// An answer whose head is there, and whose body comes while somebody asks for it. The connection ends when this is
/// dropped.
pub(crate) struct Coming {
    pub(crate) headers: HeaderMap,
    body: Incoming,
    /// `None` once it is closed. What has arrived before that can still be read.
    line: Option<Moving>,
    /// A connection whose other end is dropped takes no answer to its end.
    _sender: http1::SendRequest<String>,
}

impl Coming {
    /// The next piece of the body, or `None` at its end. It can be given up at any time, and nothing is lost.
    pub(crate) async fn next(&mut self) -> Result<Option<Bytes>, Failure> {
        loop {
            let frame = poll_fn(|context| Pin::new(&mut self.body).poll_frame(context));
            let frame = moved(&mut self.line, frame).await;
            let Some(frame) = frame else {
                return Ok(None);
            };
            // What comes behind a body says nothing about it.
            if let Ok(piece) = frame.map_err(broken)?.into_data() {
                return Ok(Some(piece));
            }
        }
    }

    /// What says that all of the body is there.
    pub(crate) fn end(&self) -> End {
        match self.body.size_hint().exact() {
            Some(bytes) => End::After(bytes),
            None if comes_in_chunks(&self.headers) => End::Marked,
            None => End::OfConnection,
        }
    }
}

/// Where the body of an answer ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum End {
    /// After so many bytes, as the other server has said. With fewer it is an error.
    After(u64),
    /// Where the other server marks it. Without the mark it is an error.
    Marked,
    /// Where the connection does. An answer that breaks off looks the same, unless the connection itself tells the two apart.
    OfConnection,
}

/// Whether the last thing that was done to the body is to cut it into chunks, as the library asks as well: then the last of
/// them says that it is the last.
fn comes_in_chunks(headers: &HeaderMap) -> bool {
    let last = headers
        .get_all(header::TRANSFER_ENCODING)
        .iter()
        .next_back();
    let last = last.and_then(|it| std::str::from_utf8(it.as_bytes()).ok());
    let last = last.and_then(|it| it.rsplit(',').next());
    last.is_some_and(|it| it.trim().eq_ignore_ascii_case("chunked"))
}

/// Waits for `work`, and moves the connection that it waits for.
async fn moved<T>(line: &mut Option<Moving>, work: impl Future<Output = T>) -> T {
    let mut work = pin!(work);
    if let Some(open) = line {
        tokio::select! {
            done = &mut work => return done,
            () = open => {}
        }
        *line = None;
    }
    work.await
}

/// Asks for `url` on a connection that is open.
pub(crate) async fn ask<S, T>(stream: S, url: &Url, to: &T) -> Result<Answer<T::Taken>, Failure>
where
    S: Read + Write + Unpin + Send + 'static,
    T: Take,
{
    let request = request(url, to.accept())?;
    let mut line = http1::Builder::new();
    line.max_buf_size(HEAD_BYTES).max_headers(HEADERS);
    let (mut sender, line) = line.handshake(stream).await.map_err(broken)?;
    let line: Moving = Box::pin(async move {
        // How it ended, whoever reads the answer finds out.
        let _ = line.await;
    });
    let mut line = Some(line);
    let response = moved(&mut line, sender.send_request(request)).await;
    let (parts, body) = response.map_err(broken)?.into_parts();
    if let Some(next) = sent_on(url, parts.status, &parts.headers)? {
        return Ok(Answer::Elsewhere(next));
    }
    if parts.status != StatusCode::OK {
        return Err(Failure::Answered(parts.status.as_u16()));
    }
    if is_packed(&parts.headers) {
        return Err(Failure::NotThere);
    }
    let coming = Coming {
        headers: parts.headers,
        body,
        line,
        _sender: sender,
    };
    Ok(Answer::Found(to.take(coming).await?))
}

/// Not what the library says: that may have the address in it.
fn broken(_: hyper::Error) -> Failure {
    Failure::NotReached
}

fn request(url: &Url, accept: &'static str) -> Result<Request<String>, Failure> {
    let path = &url[url::Position::BeforePath..url::Position::AfterQuery];
    // With the port, if it is not the usual one, and without a name and a password.
    let host = &url[url::Position::BeforeHost..url::Position::AfterPort];
    let request = Request::get(path)
        .header(header::HOST, host)
        .header(header::USER_AGENT, NAME)
        .header(header::ACCEPT, accept)
        // A few bytes could become very many.
        .header(header::ACCEPT_ENCODING, "identity")
        .header(header::CONNECTION, "close");
    request
        .body(String::new())
        .map_err(|_odd| Failure::Unsuitable)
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
