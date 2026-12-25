//! The codes, their statuses and their names on the wire.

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
        (ApiErrorCode::NotFound, 404, "not_found"),
        (ApiErrorCode::Conflict, 409, "conflict"),
        (ApiErrorCode::EmailTaken, 409, "email_taken"),
        (ApiErrorCode::SlugTaken, 409, "slug_taken"),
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
