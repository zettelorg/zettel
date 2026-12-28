//! Headers that every response of a kind carries.

use axum::extract::Request;
use axum::http::header::InvalidHeaderValue;
use axum::http::{HeaderName, HeaderValue, header};
use axum::middleware::Next;
use axum::response::Response;

use super::is_api;

/// Only the UI's own files run, connect or frame anything, with two exceptions:
///
/// - The browser may compile WebAssembly, for our own code that matches titles in the quick switcher.
///   `eval` and scripts written into the page stay forbidden.
/// - The editor and the components write some styles into the page.
const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; img-src 'self' data: blob:; \
     style-src 'self' 'unsafe-inline'; connect-src 'self'; object-src 'none'; base-uri 'none'; \
     form-action 'self'; frame-ancestors 'none'";

/// The same for a page of the UI, with what it may put into a frame.
pub(crate) fn ui_policy(frames: &str) -> Result<HeaderValue, InvalidHeaderValue> {
    HeaderValue::try_from(format!("{CONTENT_SECURITY_POLICY}; {frames}"))
}

/// For the documentation, which is somebody else's page with scripts and styles of its own.
const DOCS_POLICY: HeaderValue = HeaderValue::from_static("frame-ancestors 'none'");

/// Asks search engines not to list something.
const ROBOTS: HeaderName = HeaderName::from_static("x-robots-tag");

/// Adds them to every answer, whether it is a success or not. How long it may be kept and what it may do
/// in a browser, a handler can say itself: a file of a page is neither like the UI nor like other answers.
pub(crate) async fn describe(request: Request, next: Next) -> Response {
    let path = request.uri().path();
    let (is_api, is_docs, is_shared) = (is_api(path), is_docs(path), is_shared(path));
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    let nosniff = HeaderValue::from_static("nosniff");
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, nosniff);
    let referrer = if is_shared {
        // Its address is a secret, and nobody needs to know it but whoever has it.
        headers.insert(ROBOTS, HeaderValue::from_static("noindex, nofollow"));
        "no-referrer"
    } else {
        "same-origin"
    };
    headers
        .entry(header::REFERRER_POLICY)
        .or_insert(HeaderValue::from_static(referrer));
    let policy = if is_docs {
        DOCS_POLICY
    } else {
        HeaderValue::from_static(CONTENT_SECURITY_POLICY)
    };
    headers
        .entry(header::CONTENT_SECURITY_POLICY)
        .or_insert(policy);
    if is_api {
        // Neither a browser nor a proxy may keep it: answers depend on who asks, and some hold a
        // secret that is shown once.
        let no_store = HeaderValue::from_static("no-store");
        headers.entry(header::CACHE_CONTROL).or_insert(no_store);
    }
    response
}

/// What a public link leads to: the pages of the UI, and what they ask for.
fn is_shared(path: &str) -> bool {
    path.starts_with("/shared/") || path.starts_with("/api/shared/")
}

/// Swagger UI.
fn is_docs(path: &str) -> bool {
    path == "/api/docs" || path.starts_with("/api/docs/")
}
