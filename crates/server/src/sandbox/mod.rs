//! The empty pages in which a block shows its HTML, whoever wrote it.
//!
//! The source of such a block is shown in the browser of everybody who opens its page. It must not reach the
//! page around it, the session of the reader, or the network. That holds because of what these files are sent
//! with, however they are opened, and not because of anything in the page around them:
//!
//! - `sandbox allow-scripts` puts them into an origin of their own, without cookies and storage. They cannot
//!   navigate the page around them, open windows, send forms, save files or show dialogs.
//! - Nothing is loaded from anywhere: there are only the styles in the source itself, and pictures, sounds and
//!   fonts that are written out in it.
//! - Only pages of this server can put them into a frame.
//!
//! **Scripts and connections.** A policy covers what a page loads and asks for. It does not cover a connection
//! to another browser (WebRTC), nor one that is only opened ahead of time (`<link rel="preconnect">`), whatever
//! the directive `webrtc` promises. `Connection-Allowlist` forbids those as well, in browsers that know it. So
//! there are three pages:
//!
//! - [`STILL`] runs none: its policy names the one script of ours. The shell also takes everything out of the
//!   source that would open a connection without a script. It shows every source, in every browser, until the
//!   reader has agreed to exactly that source.
//! - [`RUN`] runs the scripts of a source, once that is so. In a browser that knows no `Connection-Allowlist` it
//!   only makes such connections harder: a source can still open one, with nothing of Zettel's in reach.
//! - [`PROBE`] holds nothing of anybody's. It tries both kinds of connection, and tells the page around it
//!   whether this browser refuses them, so that the reader is asked in words that are true for it.
//!
//! What no policy can forbid at all, the shell takes away: the clipboard, the way back in the history, the
//! keyboard before the reader has come in, messages between blocks.
//!
//! Where a frame may go is said by the policy of the page around it, see [`frame_policy`]. The source is handed
//! over by that page, so it is in no address, no log and no cache, and whoever opens one of these by itself
//! finds nothing. `docs/html-blocks.md` says what holds in which browser.

use std::sync::LazyLock;

use axum::Router;
use axum::extract::State;
use axum::http::header::InvalidHeaderValue;
use axum::http::{HeaderMap, HeaderName, HeaderValue, header};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use sha2::{Digest as _, Sha256};

use crate::app_error::AppError;
use crate::{AppState, PublicUrl};

// The browser's side has the same addresses, in `web/src/editor/ui/shown/html/`.
const RUN: &str = "/sandbox/html";
const STILL: &str = "/sandbox/still";
const PROBE: &str = "/sandbox/probe";

const SHELL: &str = include_str!("shell.html");
const PROBE_PAGE: &str = include_str!("probe.html");

/// What an origin of its own is not given anyway, unless the page around it passes it on.
const PERMISSIONS: &str = "camera=(), microphone=(), geolocation=(), display-capture=(), \
                           clipboard-read=(), clipboard-write=(), fullscreen=(), payment=(), \
                           publickey-credentials-get=(), usb=(), serial=(), hid=(), bluetooth=(), midi=()";

const CONNECTION_ALLOWLIST: HeaderName = HeaderName::from_static("connection-allowlist");
const PERMISSIONS_POLICY: HeaderName = HeaderName::from_static("permissions-policy");

/// Only the script of the shell. No other can have its hash, one in the source included.
static STILL_SCRIPTS: LazyLock<String> = LazyLock::new(|| {
    let script = SHELL
        .split_once("<script>")
        .and_then(|(_, rest)| rest.split_once("</script>"));
    // Without a script there would be nothing to allow, and the page stays empty.
    let script = script.map_or("", |(script, _)| script);
    let hash = BASE64_STANDARD.encode(Sha256::digest(script));
    format!("script-src 'sha256-{hash}'")
});

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(RUN, get(run))
        .route(STILL, get(still))
        .route(PROBE, get(probe))
}

async fn run() -> Result<Response, AppError> {
    // Safari plays lists of sounds and films that are written out, and would fetch what is on them.
    let allows = "script-src 'unsafe-inline' 'unsafe-eval'; media-src data: blob:";
    locked(SHELL, allows)
}

async fn still() -> Result<Response, AppError> {
    locked(SHELL, &STILL_SCRIPTS)
}

async fn probe(State(state): State<AppState>) -> Result<Response, AppError> {
    // What it asks for may only be refused by the list of connections.
    let asked = state.config().public_url.link(RUN);
    let allows = format!("script-src 'unsafe-inline'; connect-src {asked}");
    locked(PROBE_PAGE, &allows)
}

/// A page with all the locks but for what `allows` says.
fn locked(page: &'static str, allows: &str) -> Result<Response, AppError> {
    let headers = locks(allows).map_err(|error| AppError::Internal(error.into()))?;
    Ok((headers, Html(page)).into_response())
}

fn locks(allows: &str) -> Result<HeaderMap, InvalidHeaderValue> {
    let policy = format!(
        "sandbox allow-scripts; default-src 'none'; {allows}; style-src 'unsafe-inline'; \
         img-src data: blob:; font-src data:; form-action 'none'; \
         base-uri 'none'; frame-ancestors 'self'; webrtc 'block'"
    );
    let fixed = HeaderValue::from_static;
    let headers = [
        (header::CONTENT_SECURITY_POLICY, policy.try_into()?),
        // An empty list: no connection at all.
        (CONNECTION_ALLOWLIST, fixed("()")),
        (PERMISSIONS_POLICY, fixed(PERMISSIONS)),
        (header::X_DNS_PREFETCH_CONTROL, fixed("off")),
        (header::REFERRER_POLICY, fixed("no-referrer")),
        // A copy would keep the policy of an older version.
        (header::CACHE_CONTROL, fixed("no-store")),
    ];
    Ok(headers.into_iter().collect())
}

/// What a page of the UI may put into a frame: these, and nothing else of the same server. A frame that is
/// sent to another address of ours is asked for with the session of the reader, in Safari even from an origin
/// of its own, and one that is sent to any other could carry off what somebody typed into it.
pub(crate) fn frame_policy(public_url: &PublicUrl) -> String {
    let [run, still, probe] = [RUN, STILL, PROBE].map(|path| public_url.link(path));
    format!("frame-src {run} {still} {probe}")
}
