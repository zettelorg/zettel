//! A tool in short, for the lists. Every tool of a list is read by a model in each conversation, or by its client,
//! whether anybody needs it or not. So only those for searching, reading, writing and making pages are there with
//! all that can be said about them. Of the others a model has to know that they exist, what they do, and what plain
//! arguments they take. `find_tools` gives the rest for one that is wanted, so no description has to be cut to make
//! room for another tool.
//!
//! What is left out is said to be left out, and nothing here is what a call is checked against.

use std::sync::Arc;

use serde_json::{Map, Value, json};
use zettel_tools::{JsonObject, Tool};

use crate::definition::{OF_STRANGERS, Words, words_of};

/// What an argument is made of stays if it has no more characters than this.
const FEW: usize = 200;

/// A few words after the first sentence stay: to say that they are missing takes as many.
const A_FEW_WORDS: usize = 60;

const MORE: &str = "`find_tools` with this name has the rest.";
const FIELDS: &str = "`find_tools` has its fields.";

/// Arguments that many tools have. The instructions of the server or an earlier answer say what they are for.
const SAID_ELSEWHERE: [(&str, &str); 3] = [
    (
        "consequence",
        "Like `For good. Read by 3 people. Page: Family`. Omit to get it.",
    ),
    ("continue", "The `more` of an answer."),
    (
        "destination",
        "Like `Read by 3 people: Family`. Omit to get it.",
    ),
];

/// The text and the arguments of a tool.
pub(crate) fn in_short(tool: &Tool) -> (String, Arc<JsonObject>) {
    let whole = tool.text();
    let first = whole.split("\n\n").next().unwrap_or(whole);
    // Whose words the answer has is said wherever the tool is: a model may never ask for the rest.
    let said = whole.find(OF_STRANGERS).map(|at| at + OF_STRANGERS.len());
    let first = match (words_of(tool), said.and_then(|end| whole.get(..end))) {
        (Words::AlsoOfStrangers, Some(with_it)) => with_it,
        (Words::AlsoOfStrangers, None) | (Words::OfTheWorkspace, _) => first,
    };
    // The second sentence of those that agree to something is what they are for.
    let stays = whole.len() <= first.len() + A_FEW_WORDS || tool.agrees_to_new_readers();
    let text = if stays {
        whole.to_owned()
    } else {
        format!("{first} {MORE}")
    };
    (text, Arc::new(without_fields(tool.schema())))
}

/// The same arguments, those that have many fields without them.
fn without_fields(schema: &JsonObject) -> JsonObject {
    let arguments = schema.get("properties").and_then(Value::as_object);
    let arguments = arguments.into_iter().flatten().map(|(name, argument)| {
        let known = SAID_ELSEWHERE.iter().find(|(other, _)| other == name);
        let argument = match known {
            Some((_, about)) => json!({ "description": about, "type": "string" }),
            None if has_fields(argument) => named_only(argument),
            None => argument.clone(),
        };
        (name.clone(), argument)
    });
    let arguments = Value::Object(arguments.collect());
    // Nothing that is left refers to the types beside them.
    let rest = schema
        .iter()
        .filter(|(key, _)| !["$defs", "properties"].contains(&key.as_str()));
    let rest = rest.map(|(key, value)| (key.clone(), value.clone()));
    let mut short: JsonObject = rest.chain([("properties".to_owned(), arguments)]).collect();
    short.sort_keys();
    short
}

fn has_fields(argument: &Value) -> bool {
    let text = argument.to_string();
    text.contains(r#""$ref":"#) || (text.contains(r#""properties":"#) && text.len() > FEW)
}

/// What the argument is and of which type, as far as that is one.
fn named_only(argument: &Value) -> Value {
    let about = argument["description"].as_str();
    let about = about.map_or(FIELDS.to_owned(), |about| format!("{about} {FIELDS}"));
    let variants = argument["oneOf"].as_array().into_iter().flatten();
    let mut types = variants.map(|variant| &variant["type"]);
    let first = types.next();
    let same = first.filter(|first| types.all(|other| other == *first));
    let of = argument.get("type").or(same).filter(|it| !it.is_null());
    let mut short = Map::from_iter([("description".to_owned(), about.into())]);
    short.extend(of.map(|of| ("type".to_owned(), of.clone())));
    short.into()
}

#[cfg(test)]
#[path = "short_tests.rs"]
mod tests;
