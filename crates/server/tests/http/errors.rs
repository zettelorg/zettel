//! The codes, their statuses and their names on the wire.

use std::time::Duration;

use axum::http::header;
use axum::response::IntoResponse as _;
use zettel_api::ApiErrorCode;
use zettel_server::ApiError;

#[test]
fn every_error_code_round_trips_through_its_status() {
    for (code, status, wire) in [
        (ApiErrorCode::BadRequest, 400, "bad_request"),
        (ApiErrorCode::Unauthenticated, 401, "unauthenticated"),
        (ApiErrorCode::InvalidCredentials, 401, "invalid_credentials"),
        (ApiErrorCode::Forbidden, 403, "forbidden"),
        (ApiErrorCode::CrossOrigin, 403, "cross_origin"),
        (
            ApiErrorCode::WorkspacesByAdmins,
            403,
            "workspaces_by_admins",
        ),
        (
            ApiErrorCode::WorkspacesNotLetIn,
            403,
            "workspaces_not_let_in",
        ),
        (ApiErrorCode::NotFound, 404, "not_found"),
        (ApiErrorCode::UnknownRoute, 404, "unknown_route"),
        (ApiErrorCode::MethodNotAllowed, 405, "method_not_allowed"),
        (ApiErrorCode::Conflict, 409, "conflict"),
        (ApiErrorCode::EmailTaken, 409, "email_taken"),
        (ApiErrorCode::SlugTaken, 409, "slug_taken"),
        (ApiErrorCode::WorkspaceLimit, 409, "workspace_limit"),
        (ApiErrorCode::LastOwner, 409, "last_owner"),
        (ApiErrorCode::LastAdmin, 409, "last_admin"),
        (ApiErrorCode::LastFullAccess, 409, "last_full_access"),
        (
            ApiErrorCode::InheritedAccessIsWider,
            409,
            "inherited_access_is_wider",
        ),
        (ApiErrorCode::AccessWouldChange, 409, "access_would_change"),
        (ApiErrorCode::PageTrashed, 409, "page_trashed"),
        (ApiErrorCode::ParentTrashed, 409, "parent_trashed"),
        (ApiErrorCode::LinkInvalid, 410, "link_invalid"),
        (ApiErrorCode::PayloadTooLarge, 413, "payload_too_large"),
        (ApiErrorCode::RateLimited, 429, "rate_limited"),
        (ApiErrorCode::PageBusy, 429, "page_busy"),
        (ApiErrorCode::StillFetching, 429, "still_fetching"),
        (ApiErrorCode::Internal, 500, "internal"),
        (ApiErrorCode::Unavailable, 503, "unavailable"),
    ] {
        let error = ApiError::new(code, "x");
        assert_eq!(error.code(), code);
        assert_eq!(error.status().as_u16(), status, "{wire}");
        assert_eq!(
            serde_json::to_value(code).ok(),
            Some(serde_json::Value::from(wire))
        );
    }
    assert_eq!(ApiError::bad_request("x").code(), ApiErrorCode::BadRequest);
    assert_eq!(ApiError::not_found("x").code(), ApiErrorCode::NotFound);
    assert_eq!(ApiError::internal().code(), ApiErrorCode::Internal);
}

/// Whoever hears it is to try again, and the answer says when: for the browser, `ztl` and AI clients alike.
#[test]
fn whatever_passes_by_itself_says_when_to_try_again() {
    let away = ApiError::new(ApiErrorCode::Unavailable, "x").into_response();
    let sent = away.headers().get(header::RETRY_AFTER);
    assert_eq!(sent.map(|value| value.as_bytes()), Some(&b"2"[..]));
}

#[test]
fn a_rate_limit_says_how_long_to_wait() {
    for (wait, seconds) in [(0, "1"), (1, "1"), (1000, "1"), (1001, "2"), (90_000, "90")] {
        let limited = ApiError::rate_limited(Duration::from_millis(wait));
        assert_eq!(limited.code(), ApiErrorCode::RateLimited);
        let response = limited.into_response();
        let sent = response.headers().get(header::RETRY_AFTER);
        assert_eq!(sent.map(|value| value.as_bytes()), Some(seconds.as_bytes()));
    }
    let other = ApiError::internal().into_response();
    assert!(!other.headers().contains_key(header::RETRY_AFTER));
}
