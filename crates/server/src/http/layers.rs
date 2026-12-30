//! What surrounds every request: its name in the log, its time limit, and what becomes of a panic.

use std::any::Any;
use std::pin::pin;
use std::time::Duration;

use axum::extract::{MatchedPath, Request, State};
use axum::http::{HeaderName, HeaderValue, Method};
use axum::middleware::Next;
use axum::response::{IntoResponse as _, Response};
use percent_encoding::percent_decode_str;
use tracing::Span;
use uuid::Uuid;
use zettel_api::ApiErrorCode;
use zettel_ops::Effect;

use super::arrival::Arrival;
use super::speed::Stopped;
use crate::ApiError;
use crate::app_error::AppError;
use crate::openapi::{Takes, how_long, operation};

/// How long a request may take until its answer begins. Whatever it holds is given back then: a
/// database connection, a turn in a workspace. An open WebSocket has been answered long ago, and so has
/// a download. An upload is not limited here, nor is a file that the server fetches once it knows which: whoever reads the
/// file looks after how fast it comes.
pub(crate) const TIME_LIMIT: Duration = Duration::from_secs(30);
// So that a write that begins with the request has its own answer, which knows more than `limit_time` does.
const _: () = assert!(TIME_LIMIT.as_secs() > zettel_db::WRITE_LIMIT.as_secs());

/// Names the request in the answer, as the log does.
const REQUEST_ID: HeaderName = HeaderName::from_static("x-request-id");

/// Made here for every request. What a client sends under that name is not looked at, so nobody can
/// give two requests one name, or write into the log.
#[derive(Debug, Clone, Default)]
struct RequestId(String);

pub(crate) async fn name(mut request: Request, next: Next) -> Response {
    let id = Uuid::now_v7().to_string();
    // A UUID is always a header. Without one the answer would only lack its name.
    let header = HeaderValue::try_from(id.as_str());
    request.extensions_mut().insert(RequestId(id));
    let mut response = next.run(request).await;
    if let Ok(header) = header {
        response.headers_mut().insert(REQUEST_ID, header);
    }
    response
}

/// What the log says about a request, next to everything that happens during it. Without the query:
/// the one a sign-in provider sends people back with holds a secret. And without the secret of a public link,
/// which is in the path: whoever reads the log must not read the page.
pub(crate) fn span(request: &Request) -> Span {
    let RequestId(id) = request.extensions().get().cloned().unwrap_or_default();
    // At `info`, so that an error that is logged during the request says which one it was.
    let path = without_secrets(request.uri().path());
    tracing::info_span!("request", %id, method = %request.method(), path = path.as_str())
}

/// The path with `…` where a secret is, or part of one, so that it can be logged, or repeated in an answer.
///
/// Whatever comes after `/shared/` is the secret of a public link, also if somebody has lost the end of it or written
/// a letter in another way. Elsewhere it is everything that is as long as a secret and looks like one, whatever was
/// typed around it. No id is that long.
pub(crate) fn without_secrets(path: &str) -> String {
    let mut is_secret = false;
    let segments = path.split('/').map(|segment| {
        let was_before = std::mem::take(&mut is_secret);
        if segment.is_empty() {
            is_secret = was_before;
            return String::new();
        }
        if was_before {
            return "…".to_owned();
        }
        is_secret = percent_decode_str(segment)
            .decode_utf8_lossy()
            .eq_ignore_ascii_case("shared");
        without_digits(segment)
    });
    segments.collect::<Vec<_>>().join("/")
}

fn without_digits(path: &str) -> String {
    const DIGITS: usize = 64;
    let mut clean = String::with_capacity(path.len());
    let mut rest = path;
    while !rest.is_empty() {
        let digits = rest.bytes().take_while(u8::is_ascii_hexdigit).count();
        let (run, after) = rest.split_at(digits);
        clean.push_str(if digits >= DIGITS { "…" } else { run });
        let others = after.find(|c: char| c.is_ascii_hexdigit());
        let (between, next) = after.split_at(others.unwrap_or(after.len()));
        clean.push_str(between);
        rest = next;
    }
    clean
}

/// Gives up on a request that takes too long. If it was to change something, that may be stored all the same:
/// a `COMMIT` goes on by itself, and one that began late, because the body came late, has no answer yet. Only if the
/// body has not come in whole, nothing can have been changed.
pub(crate) async fn limit_time(
    State(limit): State<Duration>,
    request: Request,
    next: Next,
) -> Result<Response, AppError> {
    let route = request.extensions().get::<MatchedPath>();
    let route = route.map_or("", MatchedPath::as_str);
    let takes = how_long(request.method(), route)?;
    if takes == Takes::AsLongAsItsBody {
        return Ok(next.run(request).await);
    }
    // A search only reads as well, although it is a `POST`.
    let only_reads = matches!(*request.method(), Method::GET | Method::HEAD)
        || operation(request.method(), route)?.is_some_and(|it| it.effect == Effect::Read);
    let arrival = Arrival::default();
    let mut work = pin!(next.run(request.map(|body| arrival.of(body))));
    // It is not dropped before it is known what it waits for.
    if let Ok(answer) = tokio::time::timeout(limit, work.as_mut()).await {
        return Ok(answer);
    }
    if only_reads {
        tracing::error!("the request took too long and was given up");
        let message = "this took too long, try again later";
        Err(AppError::refused(ApiErrorCode::Unavailable, message))
    } else if arrival.is_awaited() {
        tracing::info!("the request did not come in whole in time");
        Err(Stopped::TooSlow.into())
    } else if takes == Takes::AsLongAsAnotherServer {
        Ok(work.await)
    } else {
        tracing::error!("the request took too long and was given up");
        Ok(ApiError::outcome_unknown().into_response())
    }
}

/// The panic itself is on stderr already: that is what the standard library does with one.
pub(crate) fn panicked(_: Box<dyn Any + Send>) -> Response {
    tracing::error!("the request panicked");
    ApiError::internal().into_response()
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::Mutex;

    use axum::Router;
    use axum::body::{Body, to_bytes};
    use axum::http::{HeaderMap, StatusCode, header};
    use axum::routing::{get, post};
    use futures_util::{StreamExt as _, stream};
    use tower::ServiceExt as _;
    use zettel_api::ApiErrorBody;
    use zettel_db::Db;
    use zettel_test_support::{passes, unreachable_pool};

    use super::*;
    use crate::{AppState, Config, http};

    async fn panic() {
        panic!("a bug");
    }

    async fn never() {
        std::future::pending().await
    }

    /// Has the whole request, and does something with it for ever.
    async fn after_reading(_: axum::body::Bytes) {
        std::future::pending().await
    }

    /// Ten seconds more than any other request has.
    async fn upload() {
        passes(TIME_LIMIT + Duration::from_secs(10)).await;
    }

    /// The same for a file that the server gets from another one, once it has read which.
    async fn fetch(_: axum::body::Bytes) {
        passes(TIME_LIMIT + Duration::from_secs(10)).await;
    }

    /// Begins at once, and goes on when every other request is given up: a download of much.
    async fn long() -> impl axum::response::IntoResponse {
        let late = async {
            passes(TIME_LIMIT + Duration::from_secs(10)).await;
            Ok("late")
        };
        let pieces = stream::iter([Ok::<_, io::Error>("early")]).chain(stream::once(late));
        let kind = [(header::CONTENT_TYPE, "application/zip")];
        (kind, Body::from_stream(pieces))
    }

    async fn fail() -> ApiError {
        tracing::error!("it went wrong");
        ApiError::internal()
    }

    /// With headers that say more than those of every answer.
    async fn describe_itself() -> impl axum::response::IntoResponse {
        let policy = "default-src 'none'; sandbox";
        [
            (header::CACHE_CONTROL, "private, no-cache"),
            (header::CONTENT_SECURITY_POLICY, policy),
            (header::X_CONTENT_TYPE_OPTIONS, "guess"),
        ]
    }

    const SEARCH: &str = "/api/workspaces/{workspace_id}/search";
    const FILES: &str = "/api/workspaces/{workspace_id}/pages/{page_id}/files";
    const FETCH: &str = "/api/workspaces/{workspace_id}/pages/{page_id}/files/fetch";

    /// Routes that behave badly, with everything around them that the real ones have.
    fn app() -> Router {
        let db = Db::from_pool(unreachable_pool().unwrap());
        let routes = Router::new()
            .route("/api/panic", get(panic))
            .route("/api/never", get(never).post(never))
            .route("/api/fail", get(fail))
            .route("/api/long", get(long))
            .route("/api/after-reading", post(after_reading))
            .route("/api/own", get(describe_itself))
            .route(FILES, get(never).post(upload))
            .route(FETCH, post(fetch))
            .route(SEARCH, post(never))
            .route("/api/docs/x", get(|| async {}))
            .route("/api/setup", post(|| async {}))
            .route("/", get(|| async {}));
        http::layers(routes, AppState::new(db, Config::for_tests()))
    }

    async fn call(uri: &str) -> Response {
        call_with(Method::GET, uri).await
    }

    async fn call_with(method: Method, uri: &str) -> Response {
        let request = Request::builder().method(method).uri(uri);
        let request = request
            .header(REQUEST_ID, "mine")
            .header("sec-fetch-site", "same-origin")
            .body(Body::empty())
            .unwrap();
        app().oneshot(request).await.unwrap()
    }

    async fn failure(uri: &str) -> (StatusCode, HeaderMap, ApiErrorCode) {
        failure_of(call(uri).await).await
    }

    async fn failure_of(response: Response) -> (StatusCode, HeaderMap, ApiErrorCode) {
        let (parts, body) = response.into_parts();
        let body = to_bytes(body, usize::MAX).await.unwrap();
        let body: ApiErrorBody = serde_json::from_slice(&body).unwrap();
        (parts.status, parts.headers, body.code)
    }

    #[test]
    fn no_secret_is_in_the_log() {
        let secret = "0123456789abcdef".repeat(4);
        for (path, logged) in [
            ("/", "/".to_owned()),
            ("/api/abc/é", "/api/abc/é".to_owned()),
            (
                "/w/family/p/0190b2f0-7c3a-7e4b-9a51-0242ac120002",
                "/w/family/p/0190b2f0-7c3a-7e4b-9a51-0242ac120002".to_owned(),
            ),
            (&format!("/shared/{secret}"), "/shared/…".to_owned()),
            (&format!("/%73hared/{secret}."), "/%73hared/…".to_owned()),
            // The end was lost in a mail, or one letter is written in another way.
            (
                &format!("/shared/{}", &secret[..62]),
                "/shared/…".to_owned(),
            ),
            (
                &format!("/api/shared//%30{}/pages", &secret[1..]),
                "/api/shared//…/pages".to_owned(),
            ),
            (&format!("/w/{secret}."), "/w/….".to_owned()),
            ("/shared", "/shared".to_owned()),
            (
                &format!("/api/shared/{}0/pages/ab", secret.to_uppercase()),
                "/api/shared/…/pages/ab".to_owned(),
            ),
        ] {
            assert_eq!(without_secrets(path), logged);
        }
    }

    #[tokio::test]
    async fn a_panic_is_an_internal_error() {
        let (status, headers, code) = failure("/api/panic").await;
        assert_eq!((status.as_u16(), code), (500, ApiErrorCode::Internal));
        assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    }

    #[tokio::test(start_paused = true)]
    async fn a_request_that_takes_too_long_is_unavailable() {
        let before = tokio::time::Instant::now();
        let (status, headers, code) = failure("/api/never").await;
        assert_eq!((status.as_u16(), code), (503, ApiErrorCode::Unavailable));
        assert_eq!(headers[header::CACHE_CONTROL], "no-store");
        assert_eq!(before.elapsed().as_secs(), 30);
    }

    /// The limit is for the time until an answer begins. What is sent then, such as an export, takes as long
    /// as it takes, and each piece leaves as it is when it is there.
    #[tokio::test(start_paused = true)]
    async fn an_answer_that_has_begun_is_sent_to_its_end() {
        let request = Request::get("/api/long").header(header::ACCEPT_ENCODING, "br, gzip");
        let before = tokio::time::Instant::now();
        let response = app().oneshot(request.body(Body::empty()).unwrap());
        let response = response.await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert!(!response.headers().contains_key(header::CONTENT_ENCODING));
        let mut pieces = response.into_body().into_data_stream();
        assert_eq!(pieces.next().await.unwrap().unwrap(), "early");
        assert_eq!(before.elapsed(), Duration::ZERO);
        assert_eq!(pieces.next().await.unwrap().unwrap(), "late");
        assert_eq!(before.elapsed().as_secs(), 40);
        assert!(pieces.next().await.is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn only_an_upload_may_take_longer() {
        let app = app();
        for (method, status) in [(Method::POST, 200), (Method::GET, 503)] {
            let request = Request::builder()
                .method(&method)
                .uri("/api/workspaces/w/pages/p/files");
            let request = request.header("sec-fetch-site", "same-origin");
            let request = request.body(Body::empty()).unwrap();
            let response = app.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), status, "{method}");
        }
    }

    /// Only the other server has as long as it needs. Whoever asks has to say what for, like everybody else.
    #[tokio::test(start_paused = true)]
    async fn a_file_that_is_fetched_may_take_longer_and_the_request_for_it_may_not() {
        let send = |body: Body| {
            let request = Request::post("/api/workspaces/w/pages/p/files/fetch");
            let request = request.header("sec-fetch-site", "same-origin").body(body);
            app().oneshot(request.unwrap())
        };
        assert_eq!(send(Body::empty()).await.unwrap().status(), StatusCode::OK);
        let before = tokio::time::Instant::now();
        let slow = Body::from_stream(stream::pending::<Result<&str, io::Error>>());
        let (status, _, code) = failure_of(send(slow).await.unwrap()).await;
        assert_eq!((status.as_u16(), code), (503, ApiErrorCode::Unavailable));
        assert_eq!(before.elapsed().as_secs(), 30);
    }

    #[tokio::test]
    async fn what_an_answer_says_about_itself_stays() {
        let headers = call("/api/own").await.headers().clone();
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-cache");
        assert_eq!(
            headers[header::CONTENT_SECURITY_POLICY],
            "default-src 'none'; sandbox"
        );
        // Nobody has a reason to turn this off.
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    }

    /// Its handler may have sent a `COMMIT`, which goes on without it.
    #[tokio::test(start_paused = true)]
    async fn nobody_knows_what_became_of_a_change_that_takes_too_long() {
        let response = call_with(Method::POST, "/api/never").await;
        let (status, _, code) = failure_of(response).await;
        assert_eq!((status.as_u16(), code), (504, ApiErrorCode::OutcomeUnknown));
        // Reading changes nothing, whether or not there is a body.
        let head = call_with(Method::HEAD, "/api/never").await;
        assert_eq!(head.status(), StatusCode::SERVICE_UNAVAILABLE);
        let search = call_with(Method::POST, "/api/workspaces/w/search").await;
        let (status, _, code) = failure_of(search).await;
        assert_eq!((status.as_u16(), code), (503, ApiErrorCode::Unavailable));
    }

    /// Whoever hears that something may be changed looks for it, and does not dare to send it again.
    #[tokio::test(start_paused = true)]
    async fn a_request_that_never_came_in_whole_has_changed_nothing() {
        let half = || stream::iter([Ok::<_, io::Error>("half")]);
        let bodies = [
            (Body::from_stream(half().chain(stream::pending())), false),
            (Body::from_stream(half()), true),
            (Body::empty(), true),
        ];
        for (body, is_whole) in bodies {
            let request =
                Request::post("/api/after-reading").header("sec-fetch-site", "same-origin");
            let request = request.body(body).unwrap();
            let response = app().oneshot(request).await.unwrap();
            let status = response.status();
            let is_told_when = response.headers().contains_key(header::RETRY_AFTER);
            let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            let ApiErrorBody { code, message, .. } = serde_json::from_slice(&body).unwrap();
            if is_whole {
                assert_eq!((status.as_u16(), code), (504, ApiErrorCode::OutcomeUnknown));
            } else {
                // No refusal: nobody has looked whether the same request came before.
                assert_eq!((status.as_u16(), code), (503, ApiErrorCode::Unavailable));
                assert!(is_told_when);
                assert!(message.contains("changed nothing"), "{message}");
            }
        }
    }

    /// The handler that has not asked for the body may have done anything.
    #[tokio::test(start_paused = true)]
    async fn nobody_knows_what_was_done_without_reading_the_request() {
        let request = Request::post("/api/never").header("sec-fetch-site", "same-origin");
        let body = Body::from_stream(stream::pending::<Result<&str, io::Error>>());
        let response = app().oneshot(request.body(body).unwrap()).await.unwrap();
        let (_, _, code) = failure_of(response).await;
        assert_eq!(code, ApiErrorCode::OutcomeUnknown);
    }

    #[tokio::test]
    async fn every_answer_says_what_a_browser_may_do_with_it() {
        for (uri, has_policy, may_be_stored) in [
            ("/", true, true),
            // Its own scripts and styles would not run under the rest of the policy.
            ("/api/docs/x", false, false),
            ("/api/docsx", true, false),
            ("/api/fail", true, false),
            ("/api/panic", true, false),
        ] {
            let headers = call(uri).await.headers().clone();
            assert_eq!(headers["x-content-type-options"], "nosniff", "{uri}");
            assert_eq!(headers["referrer-policy"], "same-origin", "{uri}");
            assert_eq!(
                headers["cross-origin-opener-policy"], "same-origin",
                "{uri}"
            );
            let policy = headers.get(header::CONTENT_SECURITY_POLICY);
            let policy = policy.unwrap().to_str().unwrap();
            assert!(policy.contains("frame-ancestors 'none'"), "{uri}");
            assert_eq!(policy.contains("script-src"), has_policy, "{uri}");
            let stored = !headers.contains_key(header::CACHE_CONTROL);
            assert_eq!(stored, may_be_stored, "{uri}");
        }
    }

    /// The address of such a page is a secret, and it is nobody's to list.
    #[tokio::test]
    async fn what_a_public_link_leads_to_tells_nobody_where_it_is() {
        for (uri, is_shared) in [
            ("/shared/ab", true),
            ("/shared/ab/cd?x", true),
            ("/api/shared/ab", true),
            ("/", false),
            ("/sharedx", false),
            ("/api/fail", false),
        ] {
            let headers = call(uri).await.headers().clone();
            let robots = headers.get("x-robots-tag");
            let expected = is_shared.then_some("noindex, nofollow");
            assert_eq!(robots.map(|it| it.to_str().unwrap()), expected, "{uri}");
            let referrer = if is_shared {
                "no-referrer"
            } else {
                "same-origin"
            };
            assert_eq!(headers["referrer-policy"], referrer, "{uri}");
        }
    }

    /// The UI matches titles with our own code, compiled to WebAssembly. The browser may compile that,
    /// and still runs no text as a script.
    #[tokio::test]
    async fn only_the_files_of_the_ui_and_webassembly_run() {
        let headers = call("/").await.headers().clone();
        // The whole of it is in `tests/http/sandbox.rs`.
        let policy = headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
        let scripts = policy
            .split("; ")
            .find_map(|rule| rule.strip_prefix("script-src "));
        let allowed: Vec<_> = scripts.unwrap().split(' ').collect();
        assert!(allowed.contains(&"'wasm-unsafe-eval'"), "{allowed:?}");
        for forbidden in ["'unsafe-eval'", "'unsafe-inline'", "*", "data:", "blob:"] {
            assert!(!allowed.contains(&forbidden), "{allowed:?}");
        }
    }

    /// The pipe's writer goes away with everything that logs, so the read ends.
    #[tokio::test]
    async fn the_log_names_the_request_like_the_answer_does_and_leaves_the_query_out() {
        let (reader, writer) = io::pipe().unwrap();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_writer(Mutex::new(writer))
            .with_ansi(false)
            .finish();
        let logging = tracing::subscriber::set_default(subscriber);
        // The body belongs to the log as well.
        let (parts, body) = call("/api/fail?code=secret").await.into_parts();
        drop((logging, body));
        let log = io::read_to_string(reader).unwrap();

        let id = parts.headers[REQUEST_ID].to_str().unwrap();
        assert_eq!(Uuid::parse_str(id).unwrap().get_version_num(), 7);
        let line = log.lines().find(|line| line.contains("it went wrong"));
        let line = line.unwrap();
        for expected in [id, "GET", "/api/fail", "ERROR"] {
            assert!(line.contains(expected), "{expected}: {line}");
        }
        assert!(!log.contains("secret") && !log.contains("mine"), "{log}");
        assert_eq!(parts.headers.get_all(REQUEST_ID).iter().count(), 1);
    }

    #[tokio::test]
    async fn links_are_limited_per_address_and_nothing_else_is() {
        let app = app();
        let call = async |method: Method, uri: &str| {
            let request = Request::builder().method(method).uri(uri);
            let request = request.header("sec-fetch-site", "same-origin");
            let request = request.body(Body::empty()).unwrap();
            app.clone().oneshot(request).await.unwrap()
        };
        for _ in 0..30 {
            assert_eq!(call(Method::POST, "/api/setup").await.status(), 200);
            // Neither a wrong method nor another route counts.
            assert_eq!(call(Method::GET, "/api/setup").await.status(), 405);
            assert_eq!(call(Method::GET, "/").await.status(), 200);
        }
        let refused = call(Method::POST, "/api/setup").await;
        assert_eq!(refused.status(), 429);
        let wait = refused.headers()[header::RETRY_AFTER].to_str().unwrap();
        assert!((1..=10).contains(&wait.parse().unwrap()), "{wait}");
        assert_eq!(call(Method::GET, "/").await.status(), 200);
    }
}
