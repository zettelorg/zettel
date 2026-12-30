//! What happens to every request and response, whatever the route.

mod again;
mod arrival;
mod assistant;
pub(crate) mod buckets;
mod callers;
mod client_ip;
pub(crate) mod connections;
mod extract;
pub(crate) mod fair;
mod file_bytes;
pub(crate) mod frames;
mod handshake;
mod haste;
mod headers;
mod keeping;
mod known;
mod layers;
pub(crate) mod lines;
mod once;
mod origin;
mod rate_limit;
mod shares;
mod short;
pub(crate) mod speed;
mod stream_body;
pub(crate) mod turns;
mod upgrade;
mod values;
mod visits;

pub(crate) use again::LostConnection;
pub(crate) use assistant::{on_its_list, only_its_reads};
pub(crate) use callers::{PATIENCE as PLACE_PATIENCE, Place, ProviderTurn, admit};
pub(crate) use client_ip::client_info;
pub(crate) use extract::{
    After, Before, Body, Client, PathParams, Publishing, Query, is_json, parse,
};
pub(crate) use file_bytes::FileBytes;
pub(crate) use handshake::{Handshake, Socket};
pub(crate) use haste::Together;
pub use haste::{Haste, Hurry, Taking};
pub(crate) use keeping::keeping;
pub(crate) use known::Documented;
pub(crate) use layers::{TIME_LIMIT, without_secrets};
pub(crate) use once::Named;
pub(crate) use origin::is_from_elsewhere;
pub(crate) use rate_limit::{FETCHES_AT_ONCE, Limits};
pub(crate) use shares::{Share, Shares};
pub(crate) use short::{NoWorkspace, around as without_workspace};
pub(crate) use stream_body::{Chunks, announced};
pub(crate) use upgrade::{Pace, last_word, say_why, upgrade_required};
pub(crate) use values::{check_values, weigh_request};
pub(crate) use visits::{Network, Parts, Visit};

use std::time::Duration;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::http::HeaderValue;
use axum::middleware::{from_fn, from_fn_with_state, map_request};
use tower_http::catch_panic::CatchPanicLayer;
use tower_http::trace::TraceLayer;

use crate::{AppState, activity, compression};

/// The largest request body, in bytes. A larger one is `payload_too_large`. Only the text of a page may be larger,
/// see `content::PageText`, and a route that takes a file counts itself.
pub(crate) const BODY_LIMIT: usize = 1024 * 1024;

/// Whether `path` belongs to the API, whether or not a route has it. Everything else is the UI's.
pub(crate) fn is_api(path: &str) -> bool {
    path == "/api" || path.starts_with("/api/")
}

/// Wraps the whole application.
pub(crate) fn layers(app: Router, state: AppState) -> Router {
    let ui_policy = frames::ui_policy(state.config());
    // The last layer added is the outermost, so read this from the end. A request passes them in
    // that order, and its answer goes back the other way: a panic and a timeout get the headers of
    // any answer, and the log covers all.
    let app = app
        // Next to the routes: nothing around them counts the second try as another request.
        .layer(from_fn(again::read_again))
        .layer(from_fn(known::known_query))
        .layer(from_fn_with_state(state.clone(), once::name_change))
        .layer(from_fn_with_state(state.clone(), activity::follow))
        .layer(from_fn_with_state(state.clone(), admit))
        .layer(from_fn_with_state(state.clone(), rate_limit::limit_links))
        .layer(from_fn(assistant::only_its_reads))
        .layer(from_fn_with_state(state, origin::same_origin_only))
        .layer(compression::layer())
        // Rewrites the request before `compression::layer` reads it.
        .layer(map_request(compression::accept_identity))
        .layer(DefaultBodyLimit::max(BODY_LIMIT));
    framed(app, TIME_LIMIT, ui_policy)
}

/// What is around whatever answers under `/api/`, for `layers` and for what is not inside of them: a name
/// in the log, the headers of an answer, and an answer after a panic and after `time_limit`.
/// `policy` is what the answers may do in a browser that say nothing about it themselves.
pub(crate) fn framed(app: Router, time_limit: Duration, policy: HeaderValue) -> Router {
    app.layer(from_fn_with_state(time_limit, layers::limit_time))
        .layer(CatchPanicLayer::custom(layers::panicked))
        .layer(from_fn_with_state(policy, headers::describe))
        .layer(TraceLayer::new_for_http().make_span_with(layers::span))
        .layer(from_fn(layers::name))
}
