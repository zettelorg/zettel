//! Agreeing that other people can read a page after a change. It is an act of its own, so it is a tool of its
//! own: the usual one cannot even say it, and nobody who approves that one approves more than they see.

use serde_json::{Map, Value};
use zettel_ops::{Asked, Fields};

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
        if let Some(properties) = schema.get_mut("properties").and_then(Value::as_object_mut) {
            properties.remove(&self.field);
        }
        if let Some(required) = schema.get_mut("required").and_then(Value::as_array_mut) {
            required.retain(|name| *name != self.field);
        }
        let variants = schema.get_mut("oneOf").and_then(Value::as_array_mut);
        for variant in variants.into_iter().flatten() {
            self.leave_out(variant);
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
