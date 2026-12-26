//! Headers that every response of a kind carries.

use axum::extract::Request;
use axum::http::{HeaderValue, header};
use axum::middleware::Next;
use axum::response::Response;

use super::is_api;

/// Only the UI's own files run, connect or frame anything, with two exceptions:
///
/// - The browser may compile WebAssembly, for our own code that matches titles in the quick switcher.
///   `eval` and scripts written into the page stay forbidden.
/// - The editor and the components write some styles into the page.
const CONTENT_SECURITY_POLICY: HeaderValue = HeaderValue::from_static(
    "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; img-src 'self' data: blob:; \
     style-src 'self' 'unsafe-inline'; connect-src 'self'; object-src 'none'; base-uri 'none'; \
     form-action 'self'; frame-ancestors 'none'",
);

/// Adds them to every answer, whether it is a success or not.
pub(crate) async fn describe(request: Request, next: Next) -> Response {
    let path = request.uri().path();
    let (is_api, is_docs) = (is_api(path), is_docs(path));
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    let nosniff = HeaderValue::from_static("nosniff");
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, nosniff);
    let same_origin = HeaderValue::from_static("same-origin");
    headers.insert(header::REFERRER_POLICY, same_origin);
    if !is_docs {
        headers.insert(header::CONTENT_SECURITY_POLICY, CONTENT_SECURITY_POLICY);
    }
    if is_api {
        // Neither a browser nor a proxy may keep it: answers depend on who asks, and some hold a
        // secret that is shown once.
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    response
}

/// Swagger UI, which is somebody else's page and brings scripts of its own.
fn is_docs(path: &str) -> bool {
    path == "/api/docs" || path.starts_with("/api/docs/")
}
