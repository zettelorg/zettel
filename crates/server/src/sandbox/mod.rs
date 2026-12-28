//! The empty page in which a block shows its HTML, whoever wrote it.
//!
//! The source of such a block is shown in the browser of everybody who opens its page. It must not reach the
//! page around it, the session of the reader, or the network, and nothing in it may run. That holds because of
//! what this file is sent with, however it is opened, and not because of anything in the page around it:
//!
//! - `sandbox allow-scripts` puts it into an origin of its own, without cookies and storage. It cannot
//!   navigate the page around it, open windows, send forms, save files or show dialogs.
//! - `script-src` names one script by its hash, the one of ours that is in the file. No script of a source
//!   has that hash, so none runs: not a `<script>`, not a handler, not an address that begins `javascript:`.
//!   No address of this server lets one run.
//! - Nothing is loaded from anywhere: there are only the styles in the source itself, and pictures and fonts
//!   that are written out in it.
//! - Only pages of this server can put it into a frame.
//!
//! A policy covers what a page loads and asks for. It does not cover a connection that is only opened ahead of
//! time (`<link rel="preconnect">`), a name that is looked up for a link, a window that the reader opens for
//! one, a file that a press saves, or a key that a source names for itself. `Connection-Allowlist` forbids the
//! first, in browsers that know it. The script of ours takes those out of a source before it stands there, and
//! stops every press on what has an address.
//!
//! Where a frame may go is said by the policy of the page around it, see [`frame_source`]. The source is handed
//! over by that page, so it is in no address, no log and no cache, and whoever opens this by itself finds
//! nothing. `docs/html-blocks.md` says it for people.

use std::sync::LazyLock;

use axum::Router;
use axum::http::header::InvalidHeaderValue;
use axum::http::{HeaderMap, HeaderName, HeaderValue, header};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use sha2::{Digest as _, Sha256};

use crate::app_error::AppError;
use crate::{AppState, PublicUrl};

// The browser's side has the same address, in `web/src/editor/ui/shown/html/frame.ts`.
const STILL: &str = "/sandbox/still";

const SHELL: &str = include_str!("shell.html");

/// What an origin of its own is not given anyway, unless the page around it passes it on.
const PERMISSIONS: &str = "camera=(), microphone=(), geolocation=(), display-capture=(), \
                           clipboard-read=(), clipboard-write=(), fullscreen=(), payment=(), \
                           publickey-credentials-get=(), usb=(), serial=(), hid=(), bluetooth=(), midi=()";

const CONNECTION_ALLOWLIST: HeaderName = HeaderName::from_static("connection-allowlist");
const PERMISSIONS_POLICY: HeaderName = HeaderName::from_static("permissions-policy");

/// Only the script of the shell. No other can have its hash, one in the source included.
static SCRIPTS: LazyLock<String> = LazyLock::new(|| {
    let script = SHELL
        .split_once("<script>")
        .and_then(|(_, rest)| rest.split_once("</script>"));
    // Without a script there would be nothing to allow, and the page stays empty.
    let script = script.map_or("", |(script, _)| script);
    let hash = BASE64_STANDARD.encode(Sha256::digest(script));
    format!("script-src 'sha256-{hash}'")
});

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(STILL, get(still))
}

async fn still() -> Result<Response, AppError> {
    let headers = locks(&SCRIPTS).map_err(|error| AppError::Internal(error.into()))?;
    Ok((headers, Html(SHELL)).into_response())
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

/// Where this page is, for the list of what a page of the UI may put into a frame (`http/frames.rs`): this,
/// and nothing else of the same server. A frame that is sent to another address of ours is asked for with the
/// session of the reader, in Safari even from an origin of its own, and one that is sent to any other could
/// carry off what somebody typed into it.
pub(crate) fn frame_source(public_url: &PublicUrl) -> String {
    public_url.link(STILL)
}
