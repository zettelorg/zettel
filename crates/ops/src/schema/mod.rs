//! The types of the document, as JSON schemas: what they contain, their fields, and how to write one
//! out for somebody who does not have the document.

mod fields;
mod written;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde_json::Value;
use utoipa::openapi::Components;

pub use self::fields::{Asked, Field, Kind, Need};
pub use self::written::Written;
use crate::problem::{Broken, Problem};

const PREFIX: &str = "#/components/schemas/";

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
    pub(crate) fn secret_in(&self, schema: &SchemaRef) -> Option<SchemaRef> {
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
        Self {
            is_composed: !children(&mut json).is_empty(),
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
    for child in children(schema) {
        has_secret |= look_into(child, references);
    }
    has_secret
}

/// The name in a `$ref` to one of the document's types.
fn reference(schema: &Value) -> Option<&str> {
    schema["$ref"].as_str()?.strip_prefix(PREFIX)
}

/// The schemas directly in this one. Everything else in it is about the values, and is never a schema
/// even if it looks like one: a property may be called `items`.
fn children(schema: &mut Value) -> Vec<&mut Value> {
    let mut found = Vec::new();
    for (keyword, value) in schema.as_object_mut().into_iter().flatten() {
        match keyword.as_str() {
            "properties" | "patternProperties" => {
                found.extend(
                    value
                        .as_object_mut()
                        .into_iter()
                        .flat_map(|all| all.values_mut()),
                );
            }
            "oneOf" | "anyOf" | "allOf" | "prefixItems" => {
                found.extend(value.as_array_mut().into_iter().flatten());
            }
            "items" | "additionalProperties" | "propertyNames" | "contentSchema" => {
                found.push(value);
            }
            _ => {}
        }
    }
    found
}

/// What is said where a type is used, and then what is said about the type.
fn both<'a>(here: Option<&'a str>, there: Option<&'a str>) -> Option<String> {
    let texts: Vec<_> = here.into_iter().chain(there).collect();
    (!texts.is_empty()).then(|| texts.join("\n"))
}

#[cfg(test)]
#[path = "../schema_tests.rs"]
mod tests;
