//! The cross-site rule: a browser does not change anything here on behalf of another site.
//!
//! Browsers send the session cookie along with requests that another site makes them send. So a
//! request that changes something has to come from a page of this server, which browsers tell in a
//! header that no page can set. So has a request for what there is little of: a turn to export.

use axum::extract::{MatchedPath, Request, State};
use axum::http::{HeaderMap, HeaderName, Method, header};
use axum::middleware::Next;
use axum::response::{IntoResponse as _, Redirect, Response};
use zettel_api::ApiErrorCode;

use crate::{ApiError, AppState};

const SEC_FETCH_SITE: HeaderName = HeaderName::from_static("sec-fetch-site");
const SEC_FETCH_MODE: HeaderName = HeaderName::from_static("sec-fetch-mode");
const SEC_FETCH_DEST: HeaderName = HeaderName::from_static("sec-fetch-dest");

/// Where the app begins. It finds the workspace by itself.
const APP: &str = "/";

/// The one route that somebody else's server calls. It sends neither header, and the handler reads
/// no cookie: it trusts only the signed token in the body.
const CALLED_BY_A_PROVIDER: (Method, &str) = (Method::POST, "/api/auth/sso/{provider}/logout");

/// The routes whose GET takes a turn, of which a person has one. Another site can make a browser follow a link
/// to one, with the cookie: it reads nothing of the answer, but the turn is taken. A test compares them with the
/// document.
const TAKE_A_TURN: [&str; 3] = [
    "/api/workspaces/{workspace_id}/export",
    "/api/workspaces/{workspace_id}/pages/{page_id}/export",
    "/api/workspaces/{workspace_id}/spaces/{space_id}/export",
];

/// Refuses what the rule refuses, before any handler or limit sees it.
pub(crate) async fn same_origin_only(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let route = request.extensions().get::<MatchedPath>();
    let route = route.map_or("", MatchedPath::as_str);
    let own = state.config().public_url.origin();
    if may_pass(request.method(), route, request.headers(), own) {
        return next.run(request).await;
    }
    if is_a_link_to_a_download(request.method(), route, request.headers()) {
        return Redirect::to(APP).into_response();
    }
    ApiError::new(
        ApiErrorCode::CrossOrigin,
        "this request does not come from the address of this server (ZETTEL_PUBLIC_URL)",
    )
    .into_response()
}

/// Whether somebody has clicked a link to an export on another site, and not a page has asked for one. The browser shows
/// the answer in place of that page, so it is the app that they get, and not an error for programs: there they can export
/// what they want, by a click of their own.
fn is_a_link_to_a_download(method: &Method, route: &str, headers: &HeaderMap) -> bool {
    *method == Method::GET
        && TAKE_A_TURN.contains(&route)
        && says_only(headers, &SEC_FETCH_MODE, "navigate")
        && says_only(headers, &SEC_FETCH_DEST, "document")
}

/// Whether the rule lets a request to `route` pass, on a server that browsers reach at `own`.
fn may_pass(method: &Method, route: &str, headers: &HeaderMap, own: &str) -> bool {
    let (provider_method, provider_route) = CALLED_BY_A_PROVIDER;
    let is_asked_of_us = changes_something(method, headers)
        || (TAKE_A_TURN.contains(&route) && is_sent_by_a_site(headers));
    !is_asked_of_us
        || (*method == provider_method && route == provider_route)
        // The cookie does not count then (`auth/principal.rs`), and no page can add this header to
        // a request to another site without asking first.
        || headers.contains_key(header::AUTHORIZATION)
        || is_from(own, headers)
}

/// A WebSocket is opened with a GET, but it is not covered by what keeps other sites from reading
/// the answer to one.
fn changes_something(method: &Method, headers: &HeaderMap) -> bool {
    let is_safe = matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS);
    !is_safe || opens_websocket(headers)
}

fn opens_websocket(headers: &HeaderMap) -> bool {
    headers
        .get_all(header::UPGRADE)
        .iter()
        .flat_map(|line| line.as_bytes().split(|byte| *byte == b','))
        .any(|protocol| protocol.trim_ascii().eq_ignore_ascii_case(b"websocket"))
}

/// Whether a browser says that a page sent it there, of whatever site, and not the person by an address of their
/// own. A program says nothing, and neither does a browser that does not trust the connection: there such a link
/// is followed as before.
fn is_sent_by_a_site(headers: &HeaderMap) -> bool {
    headers.contains_key(SEC_FETCH_SITE) && !says_only(headers, &SEC_FETCH_SITE, "none")
}

/// Whether the browser says that a page of this server sent the request. Browsers that do not know
/// `Sec-Fetch-Site`, or do not trust the connection enough to send it, send `Origin`.
fn is_from(own: &str, headers: &HeaderMap) -> bool {
    if headers.contains_key(SEC_FETCH_SITE) {
        return says_only(headers, &SEC_FETCH_SITE, "same-origin");
    }
    says_only(headers, &header::ORIGIN, own)
}

/// Whether a browser says that a page of another site sent the request. For what never reads the cookie:
/// there a client that is no browser need not say anything.
pub(crate) fn is_from_elsewhere(own: &str, headers: &HeaderMap) -> bool {
    headers.contains_key(header::ORIGIN) && !says_only(headers, &header::ORIGIN, own)
}

/// Whether the header is there and has this value in every line.
fn says_only(headers: &HeaderMap, name: &HeaderName, expected: &str) -> bool {
    let mut lines = headers.get_all(name).iter().peekable();
    lines.peek().is_some() && lines.all(|line| line == expected)
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    const OWN: &str = "https://notes.example.org";

    fn passes(method: &Method, route: &str, sent: &[(&'static str, &[u8])]) -> bool {
        let mut headers = HeaderMap::new();
        for (name, value) in sent {
            let value = HeaderValue::from_bytes(value).unwrap();
            headers.append(HeaderName::from_static(name), value);
        }
        may_pass(method, route, &headers, OWN)
    }

    type Sent = &'static [(&'static str, &'static [u8])];

    /// What a request says about where it comes from, and whether it may change something then.
    const SAID: [(Sent, bool); 21] = [
        (&[], false),
        (&[("sec-fetch-site", b"same-origin")], true),
        (&[("sec-fetch-site", b"same-site")], false),
        (&[("sec-fetch-site", b"cross-site")], false),
        (&[("sec-fetch-site", b"none")], false),
        (&[("sec-fetch-site", b"")], false),
        (&[("sec-fetch-site", b"\xff")], false),
        (&[("origin", b"https://notes.example.org")], true),
        (&[("origin", b"https://notes.example.org:8443")], false),
        (&[("origin", b"http://notes.example.org")], false),
        (&[("origin", b"https://example.org")], false),
        (&[("origin", b"https://notes.example.org.evil.test")], false),
        (&[("origin", b"null")], false),
        (&[("origin", b"")], false),
        // `Sec-Fetch-Site` decides when both are there.
        (
            &[
                ("sec-fetch-site", b"cross-site"),
                ("origin", b"https://notes.example.org"),
            ],
            false,
        ),
        (
            &[("sec-fetch-site", b"same-origin"), ("origin", b"null")],
            true,
        ),
        // A browser sends each once.
        (
            &[
                ("sec-fetch-site", b"same-origin"),
                ("sec-fetch-site", b"cross-site"),
            ],
            false,
        ),
        (
            &[
                ("origin", b"https://notes.example.org"),
                ("origin", b"https://evil.test"),
            ],
            false,
        ),
        // The cookie does not count then: see `auth/principal.rs`.
        (&[("authorization", b"Bearer x")], true),
        (&[("authorization", b"")], true),
        (
            &[("authorization", b"x"), ("sec-fetch-site", b"cross-site")],
            true,
        ),
    ];

    #[test]
    fn what_changes_something_must_come_from_this_server() {
        for (sent, allowed) in SAID {
            for method in [
                Method::POST,
                Method::PUT,
                Method::PATCH,
                Method::DELETE,
                Method::CONNECT,
            ] {
                let passed = passes(&method, "/api/auth/login", sent);
                assert_eq!(passed, allowed, "{method} {sent:?}");
            }
            for method in [Method::GET, Method::HEAD, Method::OPTIONS] {
                assert!(passes(&method, "/api/session", sent), "{method} {sent:?}");
            }
        }
    }

    #[test]
    fn a_program_need_not_say_where_it_comes_from_and_a_browser_must() {
        let own = OWN.as_bytes();
        for (origins, expected) in [
            (&[][..], false),
            (&[own], false),
            (&[b"https://notes.example.org:8443"], true),
            (&[b"http://notes.example.org"], true),
            (&[b"null"], true),
            (&[b""], true),
            (&[b"\xff"], true),
            (&[own, b"https://evil.test"], true),
        ] {
            let mut headers = HeaderMap::new();
            for origin in origins {
                let origin = HeaderValue::from_bytes(origin).unwrap();
                headers.append(header::ORIGIN, origin);
            }
            assert_eq!(is_from_elsewhere(OWN, &headers), expected, "{origins:?}");
        }
    }

    /// Other sites may open a socket to any server, and the cookie goes along.
    #[test]
    fn so_must_a_websocket() {
        for (sent, allowed) in SAID {
            for upgrade in [&b"websocket"[..], b"WebSocket", b"h2c, websocket"] {
                let mut sent = sent.to_vec();
                sent.push(("upgrade", upgrade));
                let passed = passes(&Method::GET, "/api/x", &sent);
                assert_eq!(passed, allowed, "{sent:?}");
            }
        }
        assert!(passes(&Method::GET, "/api/x", &[("upgrade", b"h2c")]));
    }

    /// It says how the last export has ended, and takes no turn.
    const BEGINS_NONE: &str = "/api/workspaces/{workspace_id}/export/state";

    /// A link on another site begins no export, and a person, a page of this server and a program do.
    #[test]
    fn another_site_takes_nobodys_turn_to_export() {
        for route in TAKE_A_TURN {
            for (sent, allowed) in SAID {
                // The address is the person's own then, or a program asks.
                let site = sent.iter().filter(|(name, _)| *name == "sec-fetch-site");
                let site: Vec<&[u8]> = site.map(|(_, said)| *said).collect();
                let by_nobody_else = site.is_empty() || site == [b"none"];
                let passed = passes(&Method::GET, route, sent);
                assert_eq!(passed, allowed || by_nobody_else, "{route} {sent:?}");
            }
            let both: Sent = &[
                ("sec-fetch-site", b"none"),
                ("sec-fetch-site", b"cross-site"),
            ];
            assert!(!passes(&Method::GET, route, both));
        }
        let elsewhere: Sent = &[("sec-fetch-site", b"cross-site")];
        assert!(passes(
            &Method::GET,
            "/api/workspaces/{workspace_id}/pages/{page_id}",
            elsewhere
        ));

        let catalog = crate::openapi::catalog().unwrap();
        let exports = catalog
            .operations()
            .iter()
            .filter(|it| it.group.as_str() == "exports" && it.path.as_str() != BEGINS_NONE);
        let exports: Vec<_> = exports.map(|it| (it.method, it.path.as_str())).collect();
        let listed = TAKE_A_TURN.map(|route| (zettel_ops::Method::Get, route));
        assert_eq!(exports, listed);
    }

    /// What a page asks for, in a frame or by a script, is refused in words for programs as before.
    #[test]
    fn only_a_click_on_a_link_to_an_export_opens_the_app() {
        let click: Sent = &[
            ("sec-fetch-site", b"cross-site"),
            ("sec-fetch-mode", b"navigate"),
            ("sec-fetch-dest", b"document"),
        ];
        let frame: Sent = &[
            ("sec-fetch-mode", b"navigate"),
            ("sec-fetch-dest", b"iframe"),
        ];
        let script: Sent = &[("sec-fetch-mode", b"no-cors"), ("sec-fetch-dest", b"image")];
        let opens = |method: Method, route: &str, sent: Sent| {
            let sent = sent.iter().map(|(name, value)| {
                let value = HeaderValue::from_bytes(value).unwrap();
                (HeaderName::from_static(name), value)
            });
            is_a_link_to_a_download(&method, route, &sent.collect())
        };
        for route in TAKE_A_TURN {
            assert!(!passes(&Method::GET, route, click), "it begins an export");
            assert!(opens(Method::GET, route, click), "{route}");
            for other in [frame, script, &[]] {
                assert!(!opens(Method::GET, route, other), "{route} {other:?}");
            }
            assert!(!opens(Method::POST, route, click), "{route}");
        }
        assert!(!opens(Method::GET, "/api/session", click));
    }

    #[test]
    fn a_provider_may_call_its_one_route() {
        let (method, route) = CALLED_BY_A_PROVIDER;
        assert!(passes(&method, route, &[]));
        for (method, route) in [
            (Method::DELETE, route),
            (Method::POST, "/api/auth/sso/{provider}/start"),
            (Method::POST, "/api/auth/logout"),
            // The path of a request to no route, and not the route itself.
            (Method::POST, ""),
        ] {
            assert!(!passes(&method, route, &[]), "{method} {route}");
        }
    }
}
