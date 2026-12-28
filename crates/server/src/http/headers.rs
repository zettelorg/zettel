//! Headers that every response of a kind carries.

use axum::extract::{Request, State};
use axum::http::{HeaderName, HeaderValue, header};
use axum::middleware::Next;
use axum::response::Response;

use super::is_api;

/// For the documentation, which is somebody else's page with scripts and styles of its own.
const DOCS_POLICY: HeaderValue = HeaderValue::from_static("frame-ancestors 'none'");

/// What a tab that was opened from a page of ours knows of that page: nothing, unless it is a page of this server
/// too. A frame of another site can open tabs, and Firefox lets such a tab send the one that it came from
/// elsewhere: with this it has nothing to send. Browsers heed it over `https` and on `localhost` only.
const OPENER: HeaderName = HeaderName::from_static("cross-origin-opener-policy");

/// Asks search engines not to list something.
const ROBOTS: HeaderName = HeaderName::from_static("x-robots-tag");

/// Adds them to every answer, whether it is a success or not. How long it may be kept and what it may do
/// in a browser, a handler can say itself: a file of a page is neither like the UI nor like other answers.
/// `ui_policy` is that of `frames.rs`.
pub(crate) async fn describe(
    State(ui_policy): State<HeaderValue>,
    request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path();
    let (is_api, is_docs, is_shared) = (is_api(path), is_docs(path), is_shared(path));
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    let nosniff = HeaderValue::from_static("nosniff");
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, nosniff);
    headers.insert(OPENER, HeaderValue::from_static("same-origin"));
    let referrer = if is_shared {
        // Its address is a secret, and nobody needs to know it but whoever has it.
        headers.insert(ROBOTS, HeaderValue::from_static("noindex, nofollow"));
        "no-referrer"
    } else {
        "same-origin"
    };
    // What says it itself keeps its own: the page in which a block shows HTML tells nobody where it is.
    headers
        .entry(header::REFERRER_POLICY)
        .or_insert(HeaderValue::from_static(referrer));
    let policy = if is_docs { DOCS_POLICY } else { ui_policy };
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
