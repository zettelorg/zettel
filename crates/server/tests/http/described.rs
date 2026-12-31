//! Compares requests that the tests make, and what they get, with what the document says about the
//! route. The command line, the MCP server and the UI know a route from the document alone: whatever is
//! wrong there, such as a body that nobody mentioned, would break all three and no handler.
//!
//! [`Call::send`](crate::support::Call::send) does this for every request.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use anyhow::{Context as _, Result, bail, ensure};
use axum::http::{Method, StatusCode, header};
use serde_json::Value;
use zettel_api::{ApiErrorBody, ApiErrorCode};
use zettel_doc::media::MediaType;
use zettel_ops::{
    Answer as Documented, Body, Catalog, ITEMS, Media, Operation, Place, SchemaRef, Shape, Written,
};

use crate::support::Answer;

static CATALOG: LazyLock<Result<Catalog, String>> = LazyLock::new(|| {
    let catalog = Catalog::read(&zettel_server::document());
    catalog.map_err(|problems| problems.to_string())
});

/// The operations of this server.
pub(crate) fn catalog() -> Result<&'static Catalog> {
    CATALOG
        .as_ref()
        .map_err(|problems| anyhow::anyhow!(problems.clone()))
}

/// The operation behind an address. `None` for what is not in the catalog: the pages of the UI, the
/// document itself, and the route for a sign-in provider.
pub(crate) fn operation(method: &Method, path: &str) -> Result<Option<&'static Operation>> {
    let is_at = |operation: &&Operation| {
        let template = operation.path.as_str();
        operation.method.to_string() == method.as_str()
            && template.split('/').count() == path.split('/').count()
            && (template.split('/').zip(path.split('/')))
                .all(|(part, given)| part.starts_with('{') || part == given)
    };
    Ok(catalog()?.operations().iter().find(is_at))
}

/// Compares a request, as its query and its body, and what came back. A request that is refused may well be
/// wrong, so then only the status is looked at.
pub(crate) fn exchange(
    operation: &Operation,
    (query, body): (&str, &[u8]),
    got: &Answer,
) -> Result<()> {
    if got.status.is_client_error() || got.status.is_server_error() {
        let status = got.status.as_u16();
        let is_known = operation.refusals.contains(&status);
        ensure!(is_known, "the document does not know the refusal {status}");
        if let Ok(ApiErrorBody {
            code: ApiErrorCode::BadRequest,
            message,
            field,
            ..
        }) = got.error()
        {
            ensure!(field.is_some(), "nobody is told what to change: {message}");
        }
        return Ok(());
    }
    request(operation, query, body)?;
    if got.status == StatusCode::SEE_OTHER && operation.group.as_str() == "exports" {
        // Somebody has clicked a link on another site, and is sent to the app. No program is a browser that says so
        // (`http/origin.rs` in the server).
        ensure!(got.headers[header::LOCATION] == "/", "it leads elsewhere");
        return Ok(());
    }
    answer(operation, got)
}

/// Whoever watches the server asks these, with whatever a monitor or a proxy adds to an address.
const ANY_QUERY: [&str; 3] = ["GET /api/health", "GET /api/ready", "GET /api/info"];

/// Whether the route takes names in its query that the document does not have.
pub(crate) fn takes_any_query(operation: &Operation) -> bool {
    let route = format!("{} {}", operation.method, operation.path.as_str());
    ANY_QUERY.contains(&route.as_str())
}

/// Compares what is sent. `query` is without its `?`, and `body` is empty for none.
pub(crate) fn request(operation: &Operation, query: &str, body: &[u8]) -> Result<()> {
    if operation.answer == Documented::Redirect {
        // A browser is sent there with whatever another server chose.
        return Ok(());
    }
    let sent = names(query);
    let known = operation
        .parameters
        .iter()
        .filter(|it| it.place == Place::Query);
    for parameter in known.clone().filter(|parameter| parameter.required) {
        let name = parameter.name.as_str();
        ensure!(
            sent.contains(name),
            "the document wants {name} in the query"
        );
    }
    let takes_any = takes_any_query(operation);
    for name in sent {
        let is_known = takes_any || known.clone().any(|parameter| parameter.name == name);
        ensure!(is_known, "the document does not know {name} in the query");
    }
    match &operation.body {
        // Some tests write "none" as `null`.
        Body::None => ensure!(
            matches!(body, b"" | b"null"),
            "the document does not know the body"
        ),
        Body::Bytes => {}
        Body::Json(schema) => {
            let mut body = serde_json::from_slice(body).context("the document wants a body")?;
            let written = written_out(schema)?;
            leave_out_nulls(&written, &written.schema, &mut body);
            fits(schema, &body).context("the body is not what the document says")?;
        }
    }
    Ok(())
}

/// The names before each `=`.
pub(crate) fn names(query: &str) -> BTreeSet<&str> {
    let pairs = query.split('&').filter(|pair| !pair.is_empty());
    pairs
        .map(|pair| pair.split_once('=').map_or(pair, |(name, _)| name))
        .collect()
}

/// Compares a successful answer.
fn answer(operation: &Operation, answer: &Answer) -> Result<()> {
    let (status, documented) = (answer.status.as_u16(), operation.status);
    // "What you have is still right", which has no bytes, and a part of a file.
    if let Documented::Bytes(bytes) = &operation.answer
        && matches!(status, 206 | 304)
    {
        return match status {
            304 => Ok(()),
            _ => of_the_kind(bytes.media, answer),
        };
    }
    ensure!(
        status == documented,
        "it is {status}, and the document says {documented}"
    );
    match &operation.answer {
        Documented::Nothing => ensure!(answer.body.is_empty(), "the document knows no answer"),
        Documented::Redirect => ensure!(
            answer.headers.contains_key(header::LOCATION),
            "leads nowhere"
        ),
        Documented::Socket => {}
        Documented::Bytes(bytes) => of_the_kind(bytes.media, answer)?,
        Documented::Events(event) => {
            let lines = std::str::from_utf8(&answer.body)?.lines();
            for data in lines.filter_map(|line| line.strip_prefix("data: ")) {
                let json = serde_json::from_str(data).context("an event is not JSON")?;
                fits(event, &json).context("an event is not what the document says")?;
            }
        }
        Documented::Json(shape) => {
            let json: Value =
                serde_json::from_slice(&answer.body).context("the document says JSON")?;
            // The MCP server passes it on without reading it, and counts on that.
            ensure!(
                json.to_string().len() == answer.body.len(),
                "the answer is not written as `serde_json` does it"
            );
            fits(shape.schema(), &json).context("the answer is not what the document says")?;
        }
    }
    Ok(())
}

/// Bytes say of themselves the kind that the document names for them.
fn of_the_kind(media: Media, answer: &Answer) -> Result<()> {
    let said = answer.headers.get(header::CONTENT_TYPE);
    let said = said.and_then(|said| said.to_str().ok());
    ensure!(
        said.is_some_and(|said| is_of(media, said)),
        "it is {said:?}, and the document says {media}"
    );
    Ok(())
}

/// Whether a type is of the kind that the document names. An archive is one type and no other. For a file the
/// document names any bytes, and the answer says what the file is: one of the types that a stored file has, so
/// never a page, never JSON and never nothing.
fn is_of(media: Media, said: &str) -> bool {
    match media {
        Media::Zip => said == media.to_string(),
        // In the one encoding that a table of this server has.
        Media::Csv => said == format!("{media}; charset=utf-8"),
        Media::File => MediaType::from_mime(said).mime() == said,
    }
}

#[test]
fn bytes_are_held_to_the_kind_that_the_document_names() {
    for (media, said, wanted) in [
        (Media::Zip, "application/zip", true),
        (Media::Zip, "application/octet-stream", false),
        (Media::Zip, "application/json", false),
        (Media::Csv, "text/csv; charset=utf-8", true),
        (Media::Csv, "text/csv", false),
        (Media::Csv, "text/plain; charset=utf-8", false),
        (Media::File, "application/octet-stream", true),
        (Media::File, "image/png", true),
        (Media::File, "application/zip", true),
        (Media::File, "text/html", false),
        (Media::File, "text/html; charset=utf-8", false),
        (Media::File, "application/json", false),
        (Media::File, "", false),
    ] {
        assert_eq!(is_of(media, said), wanted, "{media}: {said:?}");
    }
}

/// Whoever reads the document at `/api/docs` sees no mark, only words. So a route that is not built begins its
/// description with the sentence that says so, and no other route has it: the server writes it from the mark.
#[test]
fn a_route_that_is_not_built_says_so_in_words() -> Result<()> {
    for operation in catalog()?.operations() {
        let name = operation.id.as_str();
        let says = operation.details.starts_with(zettel_ops::NOT_BUILT_YET);
        ensure!(says != operation.is_built, "{name}: {}", operation.details);
        let words = operation.details.matches("Not built yet").count();
        ensure!(words == usize::from(says), "{name}: {}", operation.details);
        ensure!(!operation.summary.contains("Not built yet"), "{name}");
    }
    Ok(())
}

/// Whether there is something in an answer that is a list. An empty one fits every type.
pub(crate) fn has_items(operation: &Operation, answer: &Answer) -> Result<bool> {
    let list = match &operation.answer {
        Documented::Json(Shape::List { .. }) => {
            serde_json::from_slice::<Value>(&answer.body)?[ITEMS].take()
        }
        Documented::Json(Shape::One(_))
        | Documented::Nothing
        | Documented::Bytes(_)
        | Documented::Events(_)
        | Documented::Socket
        | Documented::Redirect => return Ok(true),
    };
    Ok(list.as_array().is_some_and(|items| !items.is_empty()))
}

/// Each type that was compared so far, written out once: that takes longer than most requests do, and a test makes
/// thousands of them.
static WRITTEN: LazyLock<Mutex<BTreeMap<String, Arc<Written>>>> = LazyLock::new(Mutex::default);

fn written_out(schema: &SchemaRef) -> Result<Arc<Written>> {
    let schemas = catalog()?.schemas();
    let mut all = WRITTEN.lock().unwrap_or_else(PoisonError::into_inner);
    let written = all
        .entry(schema.name().to_owned())
        .or_insert_with(|| Arc::new(schemas.written_out(schema)));
    Ok(Arc::clone(written))
}

fn fits(schema: &SchemaRef, json: &Value) -> Result<()> {
    let written = written_out(schema)?;
    check(&written, &written.schema, json).with_context(|| schema.name().to_owned())
}

/// Takes out what is `null` and only belongs to another variant than the one whose word is there: it says nothing either.
fn leave_out_of_others(written: &Written, variants: &[Value], json: &mut Value) {
    let Some(object) = json.as_object_mut() else {
        return;
    };
    let resolved = variants
        .iter()
        .map(|variant| match variant["$ref"].as_str() {
            Some(name) => written.defs.get(name.trim_start_matches("#/$defs/")),
            None => Some(variant),
        });
    let fields = resolved.filter_map(|it| it?["properties"].as_object());
    let fields: Vec<_> = fields.collect();
    // A field in which every variant has words of its own.
    let is_mark = |name: &String| {
        fields
            .iter()
            .all(|all| all.get(name).is_some_and(|it| it["enum"].is_array()))
    };
    let is_meant = |all: &&serde_json::Map<String, Value>| {
        let mut marks = all.iter().filter(|(name, _)| is_mark(name));
        let has_word = |(name, field): (&String, &Value)| {
            let words = field["enum"].as_array();
            words.is_some_and(|words| object.get(name).is_some_and(|it| words.contains(it)))
        };
        marks.clone().next().is_some() && marks.all(has_word)
    };
    let Some(meant) = fields.iter().copied().find(is_meant) else {
        return;
    };
    let is_of_another = |name: &String| {
        !meant.contains_key(name) && fields.iter().any(|all| all.contains_key(name))
    };
    object.retain(|name, value| !(value.is_null() && is_of_another(name)));
}

/// In a request, `null` for a field that may be left out says that it was. Only there: an answer has what its schema says.
fn leave_out_nulls(written: &Written, schema: &Value, json: &mut Value) {
    if let Some(name) = schema["$ref"].as_str() {
        if let Some(target) = written.defs.get(name.trim_start_matches("#/$defs/")) {
            leave_out_nulls(written, target, json);
        }
        return;
    }
    if let Some(variants) = schema["oneOf"].as_array() {
        leave_out_of_others(written, variants, json);
    }
    for variant in schema["oneOf"].as_array().into_iter().flatten() {
        // `check` finds the one that is meant: a field that another one does not have is no field of it.
        leave_out_nulls(written, variant, json);
    }
    if let Some(items) = json.as_array_mut() {
        for item in items {
            leave_out_nulls(written, &schema["items"], item);
        }
    } else if let Some(object) = json.as_object_mut() {
        let required = schema["required"].as_array();
        let is_required = |name: &str| required.is_some_and(|all| all.iter().any(|it| it == name));
        for (name, field) in schema["properties"].as_object().into_iter().flatten() {
            if object.get(name).is_some_and(Value::is_null) && !is_required(name) {
                object.remove(name);
            } else if let Some(value) = object.get_mut(name) {
                leave_out_nulls(written, field, value);
            }
        }
    }
}

/// A small part of JSON Schema: what the types of the API use. A field that the schema does not know is
/// an error, which is how an answer of another type is noticed.
fn check(written: &Written, schema: &Value, json: &Value) -> Result<()> {
    if let Some(name) = schema["$ref"].as_str() {
        let name = name.trim_start_matches("#/$defs/");
        let target = written.defs.get(name).context("no such type")?;
        return check(written, target, json).with_context(|| name.to_owned());
    }
    if let Some(variants) = schema["oneOf"].as_array() {
        let refusals = variants.iter().map(|variant| check(written, variant, json));
        let refusals: Result<Vec<_>, ()> = refusals.map(|it| it.err().ok_or(())).collect();
        return match refusals {
            Err(()) => Ok(()),
            Ok(refusals) => bail!("no variant fits {json}: {refusals:?}"),
        };
    }
    ensure!(
        schema["allOf"].is_null(),
        "teach this test what `allOf` means"
    );
    if let Some(words) = schema["enum"].as_array() {
        ensure!(words.contains(json), "{json} is not one of {words:?}");
    }
    ensure!(
        has_type(&schema["type"], json),
        "{json} is not {}",
        schema["type"]
    );
    if let Some(items) = json.as_array() {
        items
            .iter()
            .try_for_each(|item| check(written, &schema["items"], item))?;
    }
    match (schema["properties"].as_object(), json.as_object()) {
        (Some(properties), Some(object)) => {
            for name in schema["required"].as_array().into_iter().flatten() {
                let name = name.as_str().context("a name")?;
                ensure!(object.contains_key(name), "{name} is missing in {json}");
            }
            object.iter().try_for_each(|(name, value)| {
                let property = properties.get(name);
                let property = property.with_context(|| format!("{name} is not documented"))?;
                check(written, property, value).with_context(|| name.clone())
            })
        }
        (Some(_), None) | (None, _) => Ok(()),
    }
}

fn has_type(types: &Value, json: &Value) -> bool {
    let is = |name: &Value| match name.as_str() {
        Some("null") => json.is_null(),
        Some("string") => json.is_string(),
        Some("boolean") => json.is_boolean(),
        Some("integer") => json.is_i64() || json.is_u64(),
        Some("number") => json.is_number(),
        Some("array") => json.is_array(),
        Some("object") => json.is_object(),
        Some(_) | None => false,
    };
    types
        .as_array()
        .map_or_else(|| is(types), |types| types.iter().any(is))
}
