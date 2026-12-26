//! What happens to every request and response, whatever the route.

mod client_ip;
mod extract;
mod headers;
mod origin;
mod rate_limit;

pub(crate) use client_ip::client_info;
pub(crate) use extract::{Before, Body, Client, PathParams, Query};
pub(crate) use rate_limit::Limits;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::middleware::{from_fn, from_fn_with_state, map_request};
use tower_http::trace::TraceLayer;

use crate::{AppState, compression};

/// The largest request body, in bytes. A larger one is `payload_too_large`.
const BODY_LIMIT: usize = 1024 * 1024;

/// Whether `path` belongs to the API, whether or not a route has it. Everything else is the UI's.
pub(crate) fn is_api(path: &str) -> bool {
    path == "/api" || path.starts_with("/api/")
}

/// Wraps the whole application.
pub(crate) fn layers(app: Router, state: AppState) -> Router {
    // The last layer added is the outermost: `accept_identity` rewrites the
    // request before `compression::layer` reads it, and the trace covers all.
    app.layer(from_fn_with_state(state, origin::same_origin_only))
        .layer(compression::layer())
        .layer(map_request(compression::accept_identity))
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(from_fn(headers::no_store))
        .layer(TraceLayer::new_for_http())
}
