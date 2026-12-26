//! For the addresses that are only opened as a WebSocket.

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse as _, Response};
use zettel_api::ApiErrorCode;

use crate::ApiError;

/// For a request without what a WebSocket is opened with.
pub(crate) fn upgrade_required() -> Response {
    let message = "this address has to be opened as a WebSocket";
    let mut response = ApiError::new(ApiErrorCode::BadRequest, message).into_response();
    *response.status_mut() = StatusCode::UPGRADE_REQUIRED;
    let protocol = HeaderValue::from_static("websocket");
    response.headers_mut().insert(header::UPGRADE, protocol);
    response
}
