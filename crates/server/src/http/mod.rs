//! What happens to every request and response, whatever the route.

mod client_ip;
mod extract;
mod headers;
mod rate_limit;

pub(crate) use client_ip::client_info;
pub(crate) use extract::{Before, Body, Client, PathParams, Query};
pub(crate) use rate_limit::Limits;

use axum::Router;
use axum::middleware::{from_fn, map_request};
use tower_http::trace::TraceLayer;

use crate::compression;

/// Wraps the whole application.
pub(crate) fn layers(app: Router) -> Router {
    // The last layer added is the outermost: `accept_identity` rewrites the
    // request before `compression::layer` reads it, and the trace covers all.
    app.layer(compression::layer())
        .layer(map_request(compression::accept_identity))
        .layer(from_fn(headers::no_store))
        .layer(TraceLayer::new_for_http())
}
