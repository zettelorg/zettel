//! The types of the document, as JSON schemas: what they contain, their fields, and how to write one
//! out for somebody who does not have the document.

mod fields;
mod written;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde_json::Value;
use utoipa::openapi::Components;

pub use self::fields::{Asked, Field, Fields, Kind, Need};
pub use self::written::Written;
use crate::problem::{Broken, Problem};

const PREFIX: &str = "#/components/schemas/";

/// The format of every id. Whoever sends one may write it in more ways than the format `uuid` allows.
const ID: &str = "id";

/// The formats that a type may have. A misspelt `secret` would show what it should hide.
const FORMATS: [&str; 34] = [
    "base64",
    "block-id",
    "cell-text",
    "code-language",
    "database-or-none",
    "date",
    "date-time",
    "double",
    "email",
    "emoji",
    "file-name",
    "host-name",
    ID,
    "int32",
    "link-address",
    "moment-or-never",
    "password",
    "position",
    "property-or-none",
    "meaning-prefix",
    "provider-address",
    "provider-key",
    "recent-cursor",
    "return-path",
    "row-group",
    "row-place",
    "secret",
    "several-lines",
    "single-line",
    "slug",
    "text-anchor",
    "trash-cursor",
    "tree-cursor",
    "web-address",
];

/// The name of a type that is in the document.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SchemaRef(String);

impl SchemaRef {
    #[must_use]
    pub fn name(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SchemaRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// All types of a document. Every reference in them leads to another one.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Schemas {
    by_name: BTreeMap<String, Definition>,
    /// Types that contain themselves, or one that does.
    endless: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Definition {
    json: Value,
    /// Every reference in it, as often as it is there.
    contains: Vec<String>,
    /// Whether it consists of other schemas, with or without a name.
    is_composed: bool,
    has_secret: bool,
}

impl Schemas {
    pub(crate) fn read(components: Option<&Components>) -> (Self, Vec<Problem>) {
        let mut schemas = Self::default();
        let mut problems = Vec::new();
        for (name, schema) in components.into_iter().flat_map(|all| &all.schemas) {
            match serde_json::to_value(schema) {
                Ok(json) => {
                    let faults = faults(&mut json.clone(), Depth::Top).into_iter();
                    problems.extend(faults.map(|broken| Problem::new(name, broken)));
                    schemas.by_name.insert(name.clone(), Definition::new(json));
                }
                Err(error) => problems.push(Problem::new(name, Broken::Json(error.to_string()))),
            }
        }
        for (name, definition) in &schemas.by_name {
            let missing = |to: &&String| !schemas.by_name.contains_key(*to);
            problems.extend(definition.contains.iter().filter(missing).map(|location| {
                let (place, location) = ("a reference".to_owned(), location.clone());
                Problem::new(name, Broken::UnknownSchema { place, location })
            }));
        }
        schemas.endless = schemas.endless();
        (schemas, problems)
    }

    /// The type that a `$ref` names, if there is one.
    pub(crate) fn at(&self, location: &str) -> Option<SchemaRef> {
        let name = location.strip_prefix(PREFIX)?;
        let is_known = self.by_name.contains_key(name);
        is_known.then(|| SchemaRef(name.to_owned()))
    }

    /// The definition of a type.
    pub(crate) fn json(&self, name: &str) -> Option<&Value> {
        self.by_name.get(name).map(|it| &it.json)
    }

    /// Whether a value of this type is always null.
    pub(crate) fn is_nothing(&self, schema: &SchemaRef) -> bool {
        (self.by_name.get(schema.name())).is_some_and(|it| it.json["type"] == "null")
    }

    /// Every type that a value of this one can have in it, at any depth, and this one.
    #[must_use]
    pub fn reachable(&self, schema: &SchemaRef) -> BTreeSet<SchemaRef> {
        let mut found = BTreeSet::new();
        let mut open = vec![schema.name()];
        while let Some(name) = open.pop() {
            if found.insert(SchemaRef(name.to_owned())) {
                open.extend(self.contained(name));
            }
        }
        found
    }

    /// The first type in `schema` with a value that must not be shown.
    #[must_use]
    pub fn secret_in(&self, schema: &SchemaRef) -> Option<SchemaRef> {
        let mut reachable = self.reachable(schema).into_iter();
        reachable.find(|found| (self.by_name.get(found.name())).is_some_and(|it| it.has_secret))
    }

    fn contained(&self, name: &str) -> impl Iterator<Item = &str> {
        let definition = self.by_name.get(name).into_iter();
        definition.flat_map(|found| found.contains.iter().map(String::as_str))
    }

    /// Follows `value` to the type it names. The name is that type's.
    fn target<'a>(&'a self, value: &Value) -> Option<(&'a str, &'a Value)> {
        let (name, definition) = self.by_name.get_key_value(reference(value)?)?;
        Some((name, &definition.json))
    }

    /// Whoever is left after taking away, again and again, what contains only what was taken away.
    fn endless(&self) -> BTreeSet<String> {
        let mut left: BTreeSet<String> = self.by_name.keys().cloned().collect();
        loop {
            let ends = |name: &&String| !self.contained(name).any(|inner| left.contains(inner));
            let ending: BTreeSet<String> = left.iter().filter(ends).cloned().collect();
            if ending.is_empty() {
                return left;
            }
            left = &left - &ending;
        }
    }
}

impl Definition {
    fn new(mut json: Value) -> Self {
        let mut contains = Vec::new();
        let has_secret = look_into(&mut json, &mut contains);
        let is_composed = children(&mut json).next().is_some();
        Self {
            is_composed,
            contains,
            has_secret,
            json,
        }
    }
}

/// Collects the references of a schema, and says whether it describes a secret itself.
fn look_into(schema: &mut Value, references: &mut Vec<String>) -> bool {
    if let Some(location) = schema["$ref"].as_str() {
        references.push(reference(schema).unwrap_or(location).to_owned());
    }
    let mut has_secret = matches!(schema["format"].as_str(), Some("secret" | "password"));
    for (_, child) in children(schema) {
        has_secret |= look_into(child, references);
    }
    has_secret
}

/// Where a schema is in the definition of a type.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Depth {
    /// The definition itself.
    Top,
    /// One of its variants or parts.
    Variant,
    /// In a field or a list.
    Inside,
}

/// What programs could not make sense of. An object inside another has no name to ask for its fields by,
/// and neither the command line nor its tests would see a secret in it.
fn faults(schema: &mut Value, depth: Depth) -> Vec<Broken> {
    let mut found = Vec::new();
    if depth == Depth::Inside && schema["properties"].is_object() {
        found.push(Broken::InlineObject);
    }
    if let Some(format) = schema["format"].as_str() {
        if !FORMATS.contains(&format) {
            found.push(Broken::Format(format.to_owned()));
        }
        if matches!(format, ID | "uuid") && depth != Depth::Top {
            found.push(Broken::InlineId);
        }
    }
    for (holds, child) in children(schema) {
        let depth = match (holds, depth) {
            (Holds::Variant, Depth::Top | Depth::Variant) => Depth::Variant,
            (Holds::Variant, Depth::Inside) | (Holds::Value, _) => Depth::Inside,
        };
        found.extend(faults(child, depth));
    }
    found
}

/// The name in a `$ref` to one of the document's types.
fn reference(schema: &Value) -> Option<&str> {
    schema["$ref"].as_str()?.strip_prefix(PREFIX)
}

/// How a schema is in another one.
#[derive(Clone, Copy)]
enum Holds {
    /// It describes the same value, or a part of it.
    Variant,
    /// It describes something in the value.
    Value,
}

/// The schemas directly in this one. Everything else in it is about the values, and is never a schema
/// even if it looks like one: a property may be called `items`.
fn children(schema: &mut Value) -> impl Iterator<Item = (Holds, &mut Value)> {
    let keywords = schema.as_object_mut().into_iter().flatten();
    keywords.flat_map(|(keyword, value)| {
        let found: Vec<(Holds, &mut Value)> = match (keyword.as_str(), value) {
            ("properties" | "patternProperties", Value::Object(all)) => {
                all.values_mut().map(|it| (Holds::Value, it)).collect()
            }
            ("oneOf" | "anyOf" | "allOf", Value::Array(all)) => {
                all.iter_mut().map(|it| (Holds::Variant, it)).collect()
            }
            ("prefixItems", Value::Array(all)) => {
                all.iter_mut().map(|it| (Holds::Value, it)).collect()
            }
            ("items" | "additionalProperties" | "propertyNames" | "contentSchema", value) => {
                vec![(Holds::Value, value)]
            }
            _ => Vec::new(),
        };
        found
    })
}

/// What is said where a type is used, and then what is said about the type.
fn both<'a>(here: Option<&'a str>, there: Option<&'a str>) -> Option<String> {
    let texts: Vec<_> = here.into_iter().chain(there).collect();
    (!texts.is_empty()).then(|| texts.join("\n"))
}

#[cfg(test)]
#[path = "../schema_tests.rs"]
mod tests;
