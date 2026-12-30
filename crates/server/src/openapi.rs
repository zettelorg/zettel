//! The OpenAPI document.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use axum::http;
use serde_json::{Map, Value};
use utoipa::openapi::extensions::{Extensions, ExtensionsBuilder};
use utoipa::openapi::path::{self, Parameter, ParameterBuilder, ParameterIn};
use utoipa::openapi::schema::{AdditionalProperties, ArrayItems, SchemaType, Type};
use utoipa::openapi::{OpenApi as Document, Ref, RefOr, Required, Schema, SchemaFormat};
use utoipa::{OpenApi, ToResponse, ToSchema as _};
use zettel_api::{ApiErrorBody, ApiErrorCode, CHANGE_KEY, ChangeKey};
use zettel_ops::{Body, Catalog, NOT_BUILT, NOT_BUILT_YET, Operation, Problems};

use crate::ApiError;
use crate::app_error::AppError;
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
            // In the address after a sign-in that failed.
            zettel_api::SsoFailure,
            // In a header of every change.
            zettel_api::ChangeKey,
            // On the event socket.
            zettel_api::WorkspaceEvent,
            // On the socket of a page, inside its frames.
            zettel_api::PageServerMessage,
            zettel_api::PresentPerson,
            // In the query, where the types of a route are not found by themselves.
            zettel_api::ExportFormat,
            zettel_api::FileDisposition,
            zettel_api::ImportItemFilter,
            zettel_api::CompareWith,
            zettel_api::PublicConsent,
            zettel_api::TreeDepth,
            zettel_api::TreeLimit,
            // In the path of what a visitor asks for.
            zettel_api::PublicLinkSecret,
            // The values of `kind` on a text in a document.
            zettel_api::TextKind,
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

/// Adds the `pattern` of every text that is one line, once the routes have brought their types:
/// which characters it may hold, so that whoever reads the document can put a text right before
/// sending it.
pub(crate) fn describe_single_lines(document: &mut Document) {
    let single_line = SchemaFormat::Custom(zettel_api::SINGLE_LINE.to_owned());
    let schemas = document.components.iter_mut();
    for schema in schemas.flat_map(|components| components.schemas.values_mut()) {
        if let RefOr::T(Schema::Object(text)) = schema
            && text.format.as_ref() == Some(&single_line)
        {
            text.pattern = Some(zettel_api::SINGLE_LINE_PATTERN.to_owned());
        }
    }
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

/// Adds what the layers around the routes read and answer (`http::layers`), so that no route has to remember
/// it: 400 to a name in the query that the route does not have, 403 to a change that another site asks for, 413 to a
/// body that is too large, and the key of a change, with 409 to the second one.
pub(crate) fn describe_layers(document: &mut Document) {
    let refusal = || {
        RefOr::Ref(Ref::from_response_name(
            <ApiError as ToResponse>::response().0,
        ))
    };
    for item in document.paths.paths.values_mut() {
        if let Some(reading) = &mut item.get {
            let responses = &mut reading.responses.responses;
            // Where another server sends a browser, the query is what that one chose.
            if !responses.contains_key("303") {
                responses.entry("400".to_owned()).or_insert_with(refusal);
            }
        }
        let changes = [
            &mut item.put,
            &mut item.post,
            &mut item.patch,
            &mut item.delete,
        ];
        for operation in changes.into_iter().flatten() {
            operation
                .parameters
                .get_or_insert_default()
                .push(change_key());
            let responses = &mut operation.responses.responses;
            responses.entry("400".to_owned()).or_insert_with(refusal);
            responses.entry("409".to_owned()).or_insert_with(refusal);
            responses.entry("403".to_owned()).or_insert_with(refusal);
            if operation.request_body.is_some() {
                responses.entry("413".to_owned()).or_insert_with(refusal);
            }
        }
    }
}

/// Says of every object in the JSON body of a request that it has the names in the document and no others, as the server
/// holds it to them (`http::known`). A type that answers have too says so there as well: it is the same type.
pub(crate) fn close_requests(document: &mut Document) {
    let mut open = Vec::new();
    for item in document.paths.paths.values_mut() {
        let changes = [
            &mut item.put,
            &mut item.post,
            &mut item.patch,
            &mut item.delete,
        ];
        for operation in changes.into_iter().flatten() {
            if let Some(schema) = json_body(operation) {
                close(schema, &mut open);
            }
        }
    }
    let Some(components) = &mut document.components else {
        return;
    };
    let mut closed = BTreeSet::new();
    while let Some(name) = open.pop() {
        if let Some(schema) = components.schemas.get_mut(&name)
            && closed.insert(name)
        {
            close(schema, &mut open);
        }
    }
}

/// What a request sends as JSON. The other kinds are bytes, and the form that the server of a provider sends, which has
/// what it has.
fn json_body(operation: &mut path::Operation) -> Option<&mut RefOr<Schema>> {
    let Some(RefOr::T(body)) = &mut operation.request_body else {
        return None;
    };
    let Some(RefOr::T(content)) = body.content.get_mut("application/json") else {
        return None;
    };
    content.schema.as_mut()
}

/// Closes the objects of one schema. The types that it refers to are added to `open`.
fn close(schema: &mut RefOr<Schema>, open: &mut Vec<String>) {
    match schema {
        RefOr::Ref(reference) => {
            let name = reference.ref_location.rsplit('/').next();
            open.extend(name.map(str::to_owned));
        }
        RefOr::T(Schema::Object(object)) => {
            let is_object = object.schema_type == SchemaType::Type(Type::Object);
            if is_object && object.additional_properties.is_none() {
                object.additional_properties =
                    Some(Box::new(AdditionalProperties::FreeForm(false)));
            }
            for field in object.properties.values_mut() {
                close(field, open);
            }
        }
        RefOr::T(Schema::Array(list)) => {
            if let ArrayItems::RefOrSchema(items) = &mut list.items {
                close(items, open);
            }
        }
        RefOr::T(Schema::OneOf(union)) => {
            for variant in &mut union.items {
                close(variant, open);
            }
        }
        // No request has one, and a new kind of schema neither: `every_body_says_that_it_has_no_other_names`.
        RefOr::T(_) => {}
    }
}

/// Says in words what the mark of a route that is not built says to programs: whoever reads the document at
/// `/api/docs` sees the description of a route, and no extension. From the mark alone, so no route writes the
/// sentence, and it is gone when the mark is.
pub(crate) fn describe_what_is_not_built(document: &mut Document) {
    for item in document.paths.paths.values_mut() {
        let operations = [
            &mut item.get,
            &mut item.put,
            &mut item.post,
            &mut item.patch,
            &mut item.delete,
        ];
        for operation in operations.into_iter().flatten() {
            let mark = operation.extensions.as_ref();
            if mark.and_then(|all| all.get(NOT_BUILT)) != Some(&Value::Bool(true)) {
                continue;
            }
            let written = operation.description.take().unwrap_or_default();
            let said = format!("{NOT_BUILT_YET}\n\n{written}");
            operation.description = Some(said.trim_end().to_owned());
        }
    }
}

const MADE_ONCE: &str = "Makes sure that the change is made once. Send a new random UUID with each change, and \
    the same one when you send the same request again. If it was done before, nothing is changed and the \
    answer is `already_done`, with the id of what was made in `made`. A key is kept for a day, for your \
    account. With another path, query or body it is `bad_request`; of a file only the size is compared. \
    Signing in and out and whatever only reads take no notice of it.";

/// The header that every change takes: see `http::once`.
fn change_key() -> RefOr<Parameter> {
    let schema = Ref::from_schema_name(ChangeKey::name());
    let key = ParameterBuilder::new()
        .name(CHANGE_KEY)
        .parameter_in(ParameterIn::Header)
        .required(Required::False)
        .description(Some(MADE_ONCE))
        .schema(Some(schema));
    RefOr::T(key.build())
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

/// The document as operations, which is read once.
static CATALOG: LazyLock<Result<Catalog, Problems>> = LazyLock::new(|| Catalog::read(&document()));

/// Every operation of this server.
///
/// # Errors
///
/// If the document breaks a rule, which `gen` and the tests do not let pass.
pub(crate) fn catalog() -> Result<&'static Catalog, &'static Problems> {
    CATALOG.as_ref()
}

/// The operation of `method` on `route`, the path that axum matched. `None` for what is not in the document.
///
/// # Errors
///
/// As for [`catalog`].
pub(crate) fn operation(
    method: &http::Method,
    route: &str,
) -> Result<Option<&'static Operation>, AppError> {
    let catalog = catalog().map_err(|problems| AppError::Internal(problems.clone().into()))?;
    // axum answers it with the handler for GET.
    let is_head = *method == http::Method::HEAD;
    let method = if is_head { "GET" } else { method.as_str() };
    let method = zettel_ops::Method::from_name(method);
    Ok(method.and_then(|method| catalog.at(&method, route)))
}

/// How long a request may take, by its route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Takes {
    /// Soon there is an answer, or something is wrong.
    AMoment,
    /// It brings a file: bytes of any number, which take as long as they take. Whoever reads them looks after how fast they
    /// come.
    AsLongAsItsBody,
    /// Once it is there, the server fetches a file from another one, and looks after how fast that comes.
    AsLongAsAnotherServer,
}

/// The one operation that fetches a file.
const FETCHES_A_FILE: &str = "fetch_file";

/// # Errors
///
/// As for [`catalog`].
pub(crate) fn how_long(method: &http::Method, route: &str) -> Result<Takes, AppError> {
    let operation = operation(method, route)?;
    Ok(match operation {
        Some(it) if it.body == Body::Bytes => Takes::AsLongAsItsBody,
        Some(it) if it.id.as_str() == FETCHES_A_FILE => Takes::AsLongAsAnotherServer,
        Some(_) | None => Takes::AMoment,
    })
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
