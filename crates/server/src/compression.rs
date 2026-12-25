//! Response compression: brotli or gzip, whichever the client prefers.
//!
//! It covers everything the router serves, the JSON API and the embedded UI
//! alike.

use axum::http::{Extensions, HeaderMap, StatusCode, Version, header};
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::{Predicate, SizeAbove};

/// Below this many bytes the saving fits in the packet that is sent anyway.
const MIN_BYTES: u64 = 1024;

/// Compresses responses of at least [`MIN_BYTES`] whose type is known to
/// shrink. The features of `tower-http` decide the encodings.
pub(crate) fn layer() -> CompressionLayer<impl Predicate> {
    CompressionLayer::new().compress_when(SizeAbove::new(MIN_BYTES).and(has_compressible_type))
}

fn has_compressible_type(_: StatusCode, _: Version, headers: &HeaderMap, _: &Extensions) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(is_compressible)
}

/// A list of what to compress, not of what to skip: images, fonts, archives,
/// audio and video are compressed already, and an unknown type may be too.
/// Server-sent events are text, but compressing them would hold events back.
fn is_compressible(content_type: &str) -> bool {
    let essence = content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    match essence.as_str() {
        "text/event-stream" => false,
        "application/json" | "application/javascript" | "application/xml" | "application/wasm" => {
            true
        }
        other => other.starts_with("text/") || other.ends_with("+json") || other.ends_with("+xml"),
    }
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::body::{Body, to_bytes};
    use axum::http::{HeaderValue, Request};
    use axum::response::Response;
    use axum::routing::get;
    use tower::ServiceExt as _;

    use super::*;

    /// What a client that sends `accept` gets for `size` bytes of `content_type`.
    async fn respond(content_type: &'static str, size: usize, accept: &str) -> Response {
        let handler =
            move || async move { ([(header::CONTENT_TYPE, content_type)], "a".repeat(size)) };
        let request = Request::get("/")
            .header(header::ACCEPT_ENCODING, accept)
            .body(Body::empty())
            .unwrap();
        let app = Router::new().route("/", get(handler)).layer(layer());
        app.oneshot(request).await.unwrap()
    }

    fn encoding(response: &Response) -> Option<&HeaderValue> {
        response.headers().get(header::CONTENT_ENCODING)
    }

    #[test]
    fn compressible_types() {
        for yes in [
            "text/html; charset=utf-8",
            "text/javascript",
            "text/css",
            "application/json",
            "Application/JSON",
            "application/manifest+json",
            "image/svg+xml",
            "application/wasm",
        ] {
            assert!(is_compressible(yes), "{yes}");
        }
        for no in [
            "image/png",
            "image/webp",
            "font/woff2",
            "video/mp4",
            "application/zip",
            "application/gzip",
            "application/pdf",
            "application/octet-stream",
            "text/event-stream",
            "",
        ] {
            assert!(!is_compressible(no), "{no}");
        }
    }

    #[tokio::test]
    async fn the_client_chooses_the_encoding() {
        for (accept, want) in [
            ("br", Some("br")),
            ("gzip", Some("gzip")),
            ("gzip, deflate, br, zstd", Some("br")),
            ("br;q=0.1, gzip", Some("gzip")),
            ("zstd", None),
            ("identity", None),
        ] {
            let response = respond("text/css", 4096, accept).await;
            let got = encoding(&response).map(|value| value.to_str().unwrap());
            assert_eq!(got, want, "{accept}");
            assert_eq!(
                response.headers().get(header::VARY),
                Some(&HeaderValue::from_static("accept-encoding")),
                "{accept}: a cache must not serve one client's encoding to another"
            );
            let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            assert_eq!(body.len() < 4096, want.is_some(), "{accept}");
        }
    }

    #[tokio::test]
    async fn compressed_types_and_small_bodies_are_left_alone() {
        assert_eq!(encoding(&respond("font/woff2", 4096, "br").await), None);
        assert_eq!(encoding(&respond("image/png", 4096, "br").await), None);
        assert_eq!(encoding(&respond("text/css", 1023, "br").await), None);
        assert!(encoding(&respond("text/css", 1024, "br").await).is_some());
    }
}
