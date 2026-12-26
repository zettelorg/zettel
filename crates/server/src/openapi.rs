//! The OpenAPI document.

use serde_json::{Map, Value};
use utoipa::openapi::extensions::{Extensions, ExtensionsBuilder};
use utoipa::openapi::{OpenApi as Document, RefOr, Schema};
use utoipa::{OpenApi, ToSchema as _};
use zettel_api::{ApiErrorBody, ApiErrorCode};

use crate::ApiError;
use crate::error::status;
use crate::router::documented;

/// The parts of the document that no route brings with it. Schemas are pulled in
/// from the `body = ...` of each `#[utoipa::path]`. [`ApiErrorBody`] and the
/// [`ApiError`] response are registered here because any `/api` request can
/// produce one (unknown paths do) whether or not a route lists it.
#[derive(Debug, OpenApi)]
#[openapi(
    info(title = "zettel", description = "The HTTP API of the Zettel server."),
    components(
        schemas(
            ApiErrorBody,
            // Not in any route yet.
            zettel_api::AccessLevel,
            zettel_api::AccessListId,
            zettel_api::Icon,
            zettel_api::PageTitle,
            zettel_api::Position,
            zettel_api::SpaceId,
            zettel_api::SpaceName,
            // In the address after a sign-in that failed.
            zettel_api::SsoFailure,
            zettel_api::TakeoverReason,
            zettel_api::WorkspaceEvent,
        ),
        responses(ApiError)
    )
)]
struct Base;

/// The document before any route is added to it.
pub(crate) fn describe() -> Document {
    let mut document = Base::openapi();
    let codes = document
        .components
        .as_mut()
        .and_then(|components| components.schemas.get_mut(&*ApiErrorCode::name()));
    if let Some(RefOr::T(Schema::Object(codes))) = codes {
        codes.extensions = Some(statuses());
    }
    document
}

/// `x-status` on `ApiErrorCode`: the HTTP status of every code, so that nobody
/// who reads the document has to repeat the numbers.
fn statuses() -> Extensions {
    let table: Map<String, Value> = ApiErrorCode::ALL
        .iter()
        .map(|code| {
            let status = status(*code).as_u16();
            (code.as_str().to_owned(), status.into())
        })
        .collect();
    ExtensionsBuilder::new().add("x-status", table).build()
}

/// The whole document: what `/api/openapi.json` serves. Building it needs no
/// database, which is what lets `gen` run anywhere.
///
/// Every schema in it must have a ts-rs twin and vice versa:
/// `tests/wire_types.rs` enforces it.
#[must_use]
pub fn document() -> Document {
    documented().1
}

/// Renders the OpenAPI document exactly as it is committed to
/// `api/openapi.json`: pretty-printed with a trailing newline, so diffs are
/// readable and byte-stable.
///
/// # Errors
///
/// Fails only if the document cannot be serialized, which is a build-time bug.
pub fn openapi_json() -> Result<String, serde_json::Error> {
    let json = sorted(serde_json::to_value(document())?);
    let mut json = serde_json::to_string_pretty(&json)?;
    json.push('\n');
    Ok(json)
}

/// Sorts the keys of every object. utoipa holds the extensions of an operation
/// in a map that has another order in every run. A `Value` sorts by itself
/// only as long as no dependency turns on `serde_json/preserve_order`.
fn sorted(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<_> = map.into_iter().collect();
            entries.sort_by(|(a, _), (b, _)| a.cmp(b));
            let entries = entries.into_iter().map(|(key, value)| (key, sorted(value)));
            Value::Object(entries.collect())
        }
        Value::Array(list) => Value::Array(list.into_iter().map(sorted).collect()),
        plain @ (Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_)) => plain,
    }
}
