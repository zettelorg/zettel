//! Agreeing that other people can read a page after a change. It is an act of its own, so it is a tool of its
//! own: the usual one cannot even say it, and nobody who approves that one approves more than they see.

use serde_json::{Map, Value};
use zettel_ops::{Asked, Fields};

use crate::failure::Failure;

/// The type of the question in the API, and its two answers.
const TYPE: &str = "AccessChangeConsent";
const ASK: &str = "ask";
const ACCEPT: &str = "accept";

/// Where a route asks for consent. No tool shows the question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Question {
    field: String,
    /// In a union, only some variants ask.
    asked: Asked,
}

/// What a tool answers to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Consent {
    /// The change is refused if other people could read the page after it.
    Withheld,
    Given,
}

impl Question {
    /// Whether this is what a body asks with, at any depth.
    pub(crate) fn is_asked_by(type_name: &str) -> bool {
        type_name == TYPE
    }

    pub(crate) fn find(fields: &Fields) -> Option<Self> {
        let asks = |of: &zettel_ops::SchemaRef| Self::is_asked_by(of.name());
        let field = (fields.all.iter()).find(|it| it.of.as_ref().is_some_and(asks))?;
        Some(Self {
            field: field.name.clone(),
            asked: field.asked.clone(),
        })
    }

    /// Takes the question out of the schema of the body, also out of its variants.
    pub(crate) fn leave_out(&self, schema: &mut Value) {
        if let Some(properties) = schema["properties"].as_object_mut() {
            properties.remove(&self.field);
        }
        if let Some(required) = schema["required"].as_array_mut() {
            required.retain(|name| *name != self.field);
        }
        for variant in schema["oneOf"].as_array_mut().into_iter().flatten() {
            self.leave_out(variant);
        }
    }

    /// Refuses an answer that the model gives itself, wherever it puts it.
    pub(crate) fn is_not_answered(&self, arguments: &Map<String, Value>) -> Result<(), Failure> {
        if arguments
            .iter()
            .any(|(name, value)| self.is_in(name, value))
        {
            let message = format!(
                "`{}` is no argument of this tool: another tool agrees to a change of who can see a page",
                self.field
            );
            return Err(Failure::bad_request(message, &self.field));
        }
        Ok(())
    }

    fn is_in(&self, name: &str, value: &Value) -> bool {
        *name == self.field
            || match value {
                Value::Object(fields) => fields.iter().any(|(name, value)| self.is_in(name, value)),
                Value::Array(items) => items.iter().any(|item| self.is_in("", item)),
                Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => false,
            }
    }

    /// Answers in the place of the model.
    pub(crate) fn answer(&self, consent: Consent, body: &mut Map<String, Value>) {
        if is_asked(&self.asked, body) {
            let word = match consent {
                Consent::Withheld => ASK,
                Consent::Given => ACCEPT,
            };
            body.insert(self.field.clone(), word.into());
        }
    }
}

/// Whether a field belongs to this body.
pub(crate) fn is_asked(asked: &Asked, body: &Map<String, Value>) -> bool {
    match asked {
        Asked::Always => true,
        Asked::With { tag, words } => {
            let word = body.get(tag).and_then(Value::as_str);
            word.is_some_and(|word| words.contains(word))
        }
    }
}
