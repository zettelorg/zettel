//! Response compression: brotli or gzip, whichever the client prefers.
//!
//! It covers everything the router serves, the JSON API and the embedded UI
//! alike.

use axum::extract::Request;
use axum::http::{Extensions, HeaderMap, HeaderValue, StatusCode, Version, header};
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::{Predicate, SizeAbove};

/// Below this many bytes the saving fits in the packet that is sent anyway.
const MIN_BYTES: u64 = 1024;

/// Compresses responses of at least [`MIN_BYTES`] whose type is known to
/// shrink. The features of `tower-http` decide the encodings.
pub(crate) fn layer() -> CompressionLayer<impl Predicate> {
    CompressionLayer::new().compress_when(SizeAbove::new(MIN_BYTES).and(may_be_compressed))
}

/// Request middleware, to run before [`layer`]: a client that refuses an
/// unencoded response (`identity;q=0` or `*;q=0`) and offers nothing the
/// server has gets one anyway.
///
/// `tower-http` would answer 406, but only once the handler has run, so a
/// write would be committed and reported as failed. HTTP lets a server
/// disregard the header instead (RFC 9110, section 12.4.1).
pub(crate) async fn accept_identity(mut request: Request) -> Request {
    drop_identity_refusals(request.headers_mut());
    request
}

/// Rewrites `Accept-Encoding` without the entries that refuse `identity`. What
/// is left still says which encodings the client wants and which it refuses.
fn drop_identity_refusals(headers: &mut HeaderMap) {
    let kept: Vec<HeaderValue> = headers
        .get_all(header::ACCEPT_ENCODING)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .map(|list| {
            let kept: Vec<&str> = list
                .split(',')
                .filter(|entry| !refuses_identity(entry))
                .collect();
            kept.join(",")
        })
        .filter_map(|list| HeaderValue::from_str(&list).ok())
        .collect();
    headers.remove(header::ACCEPT_ENCODING);
    for value in kept {
        headers.append(header::ACCEPT_ENCODING, value);
    }
}

/// Whether one `Accept-Encoding` entry is `identity` or `*` with a quality of
/// zero, however many decimals that is written with.
fn refuses_identity(entry: &str) -> bool {
    let Some((coding, quality)) = entry.split_once(';') else {
        return false;
    };
    let coding = coding.trim();
    let is_zero = quality
        .trim()
        .to_ascii_lowercase()
        .strip_prefix("q=")
        .is_some_and(|digits| digits.chars().all(|c| matches!(c, '0' | '.')));
    is_zero && (coding == "*" || coding.eq_ignore_ascii_case("identity"))
}

/// A file that can be asked for in parts stays as it is: its length and its `ETag` are those of the bytes
/// that the parts are cut from.
fn may_be_compressed(_: StatusCode, _: Version, headers: &HeaderMap, _: &Extensions) -> bool {
    let has_parts = headers.contains_key(header::ACCEPT_RANGES);
    !has_parts && has_compressible_type(headers)
}

fn has_compressible_type(headers: &HeaderMap) -> bool {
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
    use axum::middleware::map_request;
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
        let app = Router::new()
            .route("/", get(handler))
            .layer(layer())
            .layer(map_request(accept_identity));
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

    #[test]
    fn a_file_that_can_come_in_parts_is_sent_as_it_is() {
        let mut headers = HeaderMap::new();
        headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/css"));
        let is_compressed = |headers: &HeaderMap| {
            may_be_compressed(
                StatusCode::OK,
                Version::HTTP_11,
                headers,
                &Extensions::new(),
            )
        };
        assert!(is_compressed(&headers));
        headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
        assert!(!is_compressed(&headers));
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
            // Refusals. What the client does accept still decides.
            ("*;q=0", None),
            ("*; Q=0.000", None),
            ("identity;q=0", None),
            ("identity;q=0, *;q=0", None),
            ("br;q=0, gzip;q=0, identity;q=0, *;q=0", None),
            ("br;q=0, gzip;q=0, *", None),
            ("br, *;q=0", Some("br")),
            ("gzip;q=0.5, identity;q=0", Some("gzip")),
            ("gzip;q=0, *;q=0.5", Some("br")),
        ] {
            let response = respond("text/css", 4096, accept).await;
            assert_eq!(response.status(), StatusCode::OK, "{accept}");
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
