//! Headers that every response of a kind carries.

use axum::extract::Request;
use axum::http::{HeaderValue, header};
use axum::middleware::Next;
use axum::response::Response;

use super::is_api;

/// Nothing under `/api/` may be stored by a browser or a proxy: answers depend on who asks, and
/// some hold a secret that is shown once. Errors are included.
pub(crate) async fn no_store(request: Request, next: Next) -> Response {
    let is_api = is_api(request.uri().path());
    let mut response = next.run(request).await;
    if is_api {
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    response
}
