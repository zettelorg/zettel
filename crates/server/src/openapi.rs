//! The OpenAPI document.

use serde_json::Value;
use utoipa::openapi::OpenApi as Document;
use utoipa::{Modify, OpenApi};
use zettel_api::ApiErrorBody;

use crate::{ApiError, identity, meta, tenancy};

/// The whole document. Each area of the API lists its own paths in a `Doc`,
/// and `Merge` puts them together here; schemas are pulled in from the
/// `body = ...` of each `#[utoipa::path]`. [`ApiErrorBody`] and
/// the [`ApiError`] response are registered explicitly because any `/api`
/// request can produce one (unknown paths do) whether or not a route lists
/// it. Routes that can fail reference it as
/// `(status = 404, response = ApiError)`.
///
/// Every schema here must have a ts-rs twin and vice versa:
/// `tests/wire_types.rs` enforces it. Building it needs no database, which
/// is what lets `gen` run anywhere.
#[derive(Debug, OpenApi)]
#[openapi(
    info(title = "zettel", description = "The HTTP API of the Zettel server."),
    modifiers(&Merge),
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
            zettel_api::TakeoverReason,
        ),
        responses(ApiError)
    )
)]
pub struct ApiDoc;

struct Merge;

impl Modify for Merge {
    fn modify(&self, document: &mut Document) {
        for area in [
            meta::Doc::openapi(),
            identity::Doc::openapi(),
            tenancy::Doc::openapi(),
        ] {
            document.merge(area);
        }
    }
}

/// Renders the OpenAPI document exactly as it is committed to
/// `api/openapi.json`: pretty-printed with a trailing newline, so diffs are
/// readable and byte-stable.
///
/// # Errors
///
/// Fails only if the document cannot be serialized, which is a build-time bug.
pub fn openapi_json() -> Result<String, serde_json::Error> {
    let document = sorted(serde_json::to_value(ApiDoc::openapi())?);
    let mut json = serde_json::to_string_pretty(&document)?;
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
