//! A call for a change that a tool which runs others did not make.

use std::sync::{Arc, OnceLock};

use serde_json::Value;
use zettel_tools::{Api, Failure, JsonObject, Tool};

/// What a program named that wanted a change and was turned away before any route heard of it. The route writes down whatever
/// it refuses, and here none is asked: so whoever let the request in puts this into its extensions, looks into it when the
/// answer is there, and writes that down. Clones share it.
#[derive(Debug, Clone, Default)]
pub struct TurnedAway(Arc<OnceLock<Wanted>>);

/// The change that a program wanted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    /// The id of its operation, which is the name of the tool.
    pub operation: String,
    /// What it was to change, as the program has written it: the last id that the address of the route would have had.
    pub subject: Option<String>,
}

impl TurnedAway {
    #[must_use]
    pub fn wanted(&self) -> Option<&Wanted> {
        self.0.get()
    }
}

/// Why a tool that runs others does not run this one. It becomes an answer by [`told`](Self::told) alone, which notes the
/// call: so none is refused here without a word to the owner of the token.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct NotByThis(String);

impl NotByThis {
    pub(crate) fn because(message: String) -> Self {
        Self(message)
    }

    /// The answer to the call for `tool` with these arguments.
    pub(crate) fn told(self, tool: &Tool, arguments: &JsonObject, api: &Api<'_>) -> Failure {
        if let Some(TurnedAway(noted)) = api.outer.extensions.get() {
            let ids = tool.route().path.placeholders();
            let last = ids.filter(|name| name.ends_with("_id") && *name != "workspace_id");
            let subject = last.last().and_then(|name| arguments.get(name));
            // One request has one call.
            let _ = noted.set(Wanted {
                operation: tool.name().to_owned(),
                subject: subject.and_then(Value::as_str).map(str::to_owned),
            });
        }
        let Self(message) = self;
        Failure::bad_request(message, "name")
    }
}
