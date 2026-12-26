//! Small documents to read.

use serde_json::{Value, json};
use utoipa::openapi::OpenApi;

use crate::problem::Problems;
use crate::{Catalog, Operation};

/// A document with these routes, each `("get /api/pages", operation)`, and these types besides `Page`,
/// `PageId` and `PageEdit`.
pub(crate) fn document(routes: &[(&str, Value)], types: &Value) -> OpenApi {
    let mut paths = json!({});
    for (route, operation) in routes {
        let (method, path) = route.split_once(' ').expect("a method and a path");
        paths[path][method] = operation.clone();
    }
    let mut schemas = json!({
        "Page": { "type": "object", "properties": { "id": reference("PageId") } },
        "PageId": { "type": "string", "format": "uuid" },
        "PageEdit": { "type": "object", "properties": {} },
    });
    for (name, schema) in types.as_object().expect("types") {
        schemas[name] = schema.clone();
    }
    serde_json::from_value(json!({
        "openapi": "3.1.0", "info": { "title": "t", "version": "1" }, "paths": paths,
        "components": { "schemas": schemas },
    }))
    .expect("a valid document")
}

pub(crate) fn reference(name: &str) -> Value {
    json!({ "$ref": format!("#/components/schemas/{name}") })
}

pub(crate) fn content(schema: &Value) -> Value {
    json!({ "application/json": { "schema": schema } })
}

/// A 200 with this schema.
pub(crate) fn answers(schema: &Value) -> Value {
    json!({ "200": { "description": "", "content": content(schema) } })
}

pub(crate) fn parameter(place: &str, name: &str, required: bool, schema: &Value) -> Value {
    json!({
        "in": place, "name": name, "required": required, "schema": schema, "description": "What it is",
    })
}

/// `PUT /api/pages/{page_id}`, which keeps every rule.
pub(crate) const ROUTE: &str = "put /api/pages/{page_id}";

pub(crate) fn good() -> Value {
    json!({
        "operationId": "change_page",
        "tags": ["pages"],
        "summary": "Changes the title\nor the icon of a page.",
        "description": "`conflict`: the page is in the trash.",
        "x-audience": "member",
        "x-token": "write",
        "x-effect": "change",
        "parameters": [parameter("path", "page_id", true, &reference("PageId"))],
        "requestBody": { "content": content(&reference("PageEdit")), "required": true },
        "responses": answers(&reference("Page")),
    })
}

/// `operation` with these values in place of its own. `null` takes one away.
pub(crate) fn with(mut operation: Value, changes: &Value) -> Value {
    let all = operation.as_object_mut().expect("an operation");
    for (key, value) in changes.as_object().expect("changes") {
        if value.is_null() {
            all.remove(key);
        } else {
            all.insert(key.clone(), value.clone());
        }
    }
    operation
}

pub(crate) fn read(route: &str, operation: Value, types: &Value) -> Result<Catalog, Problems> {
    Catalog::read(&document(&[(route, operation)], types))
}

/// The only operation of a document with nothing else.
pub(crate) fn only(route: &str, operation: Value) -> Operation {
    let catalog = read(route, operation, &json!({})).expect("a good route");
    let [operation] = catalog.operations() else {
        panic!("one operation");
    };
    operation.clone()
}

/// What is wrong with [`ROUTE`] after these changes, one sentence for each problem.
pub(crate) fn complaints(changes: &Value, types: &Value) -> Vec<String> {
    match read(ROUTE, with(good(), changes), types) {
        Ok(_) => Vec::new(),
        Err(problems) => problems.iter().map(ToString::to_string).collect(),
    }
}
