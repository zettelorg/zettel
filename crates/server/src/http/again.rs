//! Reading once more what the database went away in the middle of.
//!
//! When Postgres is restarted, or another one takes its place, whoever waits for an answer at that moment would hear of
//! it, although the very same question has an answer a moment later. A question changes nothing, so it can be asked
//! again. Once: whatever is still wrong then is for whoever asked to know. What changes something is done again where it
//! is known that nothing was stored: see `retry` in `zettel-db`.

use axum::body::Body;
use axum::extract::Request;
use axum::http::{Method, header};
use axum::middleware::Next;
use axum::response::Response;

/// Stands on an answer which says that the connection to the database was lost. The client does not get it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LostConnection;

/// Has a `GET` answered once more if the first answer was lost with its connection.
pub(super) async fn read_again(request: Request, next: Next) -> Response {
    // Whoever asks for a socket has the connection of this very request given over to them, which happens once.
    let only_reads = matches!(*request.method(), Method::GET | Method::HEAD)
        && !request.headers().contains_key(header::UPGRADE);
    if !only_reads {
        return next.run(request).await;
    }
    let (parts, body) = request.into_parts();
    let again = Request::from_parts(parts.clone(), Body::empty());
    let response = next.clone().run(Request::from_parts(parts, body)).await;
    if response.extensions().get::<LostConnection>().is_none() {
        return response;
    }
    tracing::info!("the connection to the database was lost, and what was asked is read again");
    next.run(again).await
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::Router;
    use axum::http::StatusCode;
    use axum::middleware::from_fn;
    use axum::response::IntoResponse as _;
    use axum::routing::get;
    use tower::ServiceExt as _;

    use super::*;

    /// Asks a route whose first answers are lost, and says how it ended and how often it was asked.
    async fn asked(request: Request, lost: usize) -> (StatusCode, usize) {
        let times = Arc::new(AtomicUsize::new(0));
        let route = {
            let times = Arc::clone(&times);
            move || async move {
                if times.fetch_add(1, Ordering::SeqCst) < lost {
                    let mut lost = StatusCode::SERVICE_UNAVAILABLE.into_response();
                    lost.extensions_mut().insert(LostConnection);
                    return lost;
                }
                StatusCode::OK.into_response()
            }
        };
        let app = Router::new()
            .route("/", get(route.clone()).post(route))
            .layer(from_fn(read_again));
        let status = app.oneshot(request).await.unwrap().status();
        (status, times.load(Ordering::SeqCst))
    }

    #[tokio::test]
    async fn only_what_reads_is_asked_again_and_only_once() {
        let request = |method| {
            let request = Request::builder().method(method).uri("/");
            request.body(Body::empty()).unwrap()
        };
        let (ok, away) = (StatusCode::OK, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(asked(request(Method::GET), 0).await, (ok, 1));
        assert_eq!(asked(request(Method::GET), 1).await, (ok, 2));
        assert_eq!(asked(request(Method::HEAD), 1).await, (ok, 2));
        assert_eq!(asked(request(Method::GET), 2).await, (away, 2));
        assert_eq!(asked(request(Method::POST), 1).await, (away, 1));
        let mut socket = request(Method::GET);
        let websocket = axum::http::HeaderValue::from_static("websocket");
        socket.headers_mut().insert(header::UPGRADE, websocket);
        assert_eq!(asked(socket, 1).await, (away, 1));
    }
}
