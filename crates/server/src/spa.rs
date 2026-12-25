//! Serves the single-page app from `web/dist`, embedded at compile time.
//!
//! Embedding is behind the non-default `embed-ui` feature because rust-embed
//! fails the build when the folder is missing, and requiring node for every
//! `cargo check` would be hostile. Without the feature every non-API path
//! answers with a short plain-text hint.

use axum::http::{StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};

/// Serves an embedded file, falling back to `index.html` so client-side routes
/// (deep links like `/settings`) boot the app. Missing files under `assets/`
/// stay 404s: they are content-hashed, and answering with HTML would turn a
/// stale `index.html` into a confusing script parse error.
pub(crate) async fn serve(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };

    match asset(path) {
        Some(response) => response,
        None if path.starts_with("assets/") => StatusCode::NOT_FOUND.into_response(),
        None => asset("index.html").unwrap_or_else(missing_ui),
    }
}

#[cfg(feature = "embed-ui")]
fn asset(path: &str) -> Option<Response> {
    use axum::http::HeaderValue;

    // Relative to this crate's manifest directory.
    #[derive(rust_embed::Embed)]
    #[folder = "../../web/dist"]
    struct Assets;

    let file = <Assets as rust_embed::Embed>::get(path)?;
    let content_type = HeaderValue::from_str(file.metadata.mimetype()).ok()?;
    // Vite content-hashes everything under assets/, so those can be cached
    // forever. index.html names the current hashes and must never be cached.
    let cache_control = if path.starts_with("assets/") {
        HeaderValue::from_static("public, max-age=31536000, immutable")
    } else {
        HeaderValue::from_static("no-store")
    };
    Some(
        (
            [
                (header::CONTENT_TYPE, content_type),
                (header::CACHE_CONTROL, cache_control),
            ],
            file.data.into_owned(),
        )
            .into_response(),
    )
}

#[cfg(not(feature = "embed-ui"))]
fn asset(_path: &str) -> Option<Response> {
    None
}

/// Served when there is no UI to serve: a plain explanation rather than a bare
/// 404 that reads like a routing bug.
fn missing_ui() -> Response {
    (
        StatusCode::NOT_FOUND,
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        "No UI is bundled in this build. The API is at /api (docs: /api/docs).\n\
         To bundle the UI: build web/ (pnpm build), then \
         cargo build -p zettel-server --features embed-ui\n\
         During development run the Vite dev server instead (mise run dev:ui).\n",
    )
        .into_response()
}
