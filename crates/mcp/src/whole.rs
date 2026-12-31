//! A tool that every list has whole: what it does, when it is the right one, how it is called, and each argument with where
//! its value comes from. A model that has read this makes the right call at once. What it does not have is what a model
//! has no use for before something went wrong: every error, which says itself what to do, and how long a text may be.
//! `find_tools` has that too, and it is what a call is checked against.

use std::sync::Arc;

use serde_json::Value;
use zettel_tools::{JsonObject, Tool};

/// What a schema says about the size and the form of a value, and that there are no other arguments. If a model has to know
/// it, the description has it in words, and whoever sends another name is told which one was meant.
const NOT_IN_A_LIST: [&str; 8] = [
    "additionalProperties",
    "format",
    "maxItems",
    "maxLength",
    "maximum",
    "minItems",
    "minLength",
    "minimum",
];

/// The text and the arguments of a tool.
pub(crate) fn whole(tool: &Tool) -> (String, Arc<JsonObject>) {
    let schema = for_a_list(tool.schema().as_ref().clone());
    (tool.use_of().to_owned(), Arc::new(schema))
}

/// The arguments of a tool as a list has them, whole or in short.
pub(crate) fn for_a_list(mut schema: JsonObject) -> JsonObject {
    without_limits_in(&mut schema);
    schema
}

fn without_limits_in(schema: &mut JsonObject) {
    schema.retain(|keyword, value| {
        let is_nothing = value.as_array().is_some_and(Vec::is_empty);
        !NOT_IN_A_LIST.contains(&keyword.as_str()) && !is_nothing
    });
    let is_described = schema.contains_key("description");
    // Their keys are names, and not keywords.
    for named in ["properties", "$defs"] {
        let schemas = schema.get_mut(named).and_then(Value::as_object_mut);
        let schemas = schemas.into_iter().flatten().map(|(_, schema)| schema);
        schemas.for_each(without_limits);
    }
    if let Some(variants) = schema.get_mut("oneOf").and_then(Value::as_array_mut) {
        variants.iter_mut().for_each(without_limits);
    }
    if let Some(items) = schema.get_mut("items") {
        without_limits(items);
        // The list has said what is in it.
        if is_described && let Some(items) = items.as_object_mut() {
            // `remove` would put the last keyword in its place where a map keeps its order.
            items.retain(|keyword, _| keyword != "description");
        }
    }
}

fn without_limits(schema: &mut Value) {
    if let Some(schema) = schema.as_object_mut() {
        without_limits_in(schema);
    }
}

#[cfg(test)]
#[path = "whole_tests.rs"]
mod tests;
