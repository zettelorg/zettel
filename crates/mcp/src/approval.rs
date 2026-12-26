//! The line that says what a change does. A person approves a call by looking at its arguments, and an id says
//! nothing to them, so the line is one of the arguments. The model only passes it on: whoever makes the change
//! says what is true, and undoes the change if the model has said something else.

use std::sync::{Arc, Mutex, PoisonError};

use zettel_ops::Effect;

/// Goes along with every request that changes something, in its extensions.
#[derive(Debug, Clone)]
pub struct Approval {
    tool: Arc<str>,
    said: Arc<str>,
    /// What is true, once somebody has found that it is not what was said.
    truth: Arc<Mutex<Option<String>>>,
}

impl Approval {
    pub(crate) fn new(tool: &str, said: &str) -> Self {
        Self {
            tool: tool.into(),
            said: said.into(),
            truth: Arc::default(),
        }
    }

    /// The tool that was called. Two of them can be the same route.
    #[must_use]
    pub fn tool(&self) -> &str {
        &self.tool
    }

    /// Whether the program only asks what the change would do. No line is this, so it is never made.
    #[must_use]
    pub fn is_question(&self) -> bool {
        &*self.said == ASK
    }

    /// Whether the change that does this was approved. Ask it when the change is made and can still be undone.
    #[must_use]
    pub fn covers(&self, line: String) -> bool {
        let is_true = *self.said == *line;
        // The last answer counts: a change that ran into another one is made again.
        *self.truth.lock().unwrap_or_else(PoisonError::into_inner) = (!is_true).then_some(line);
        is_true
    }

    /// The true line, if the change was not made because of it.
    #[must_use]
    pub fn missing(&self) -> Option<String> {
        let truth = self.truth.lock();
        truth.unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// What a program says that does not have the line.
pub(crate) const ASK: &str = "?";

/// What the argument is called. `None` for a tool that only reads.
pub(crate) fn argument(effect: Effect) -> Option<&'static str> {
    match effect {
        Effect::Read => None,
        Effect::Add | Effect::Change => Some("destination"),
        Effect::Share | Effect::Destroy => Some("consequence"),
    }
}

/// What a model is told about it.
pub(crate) const ABOUT: &str = "The server's line about this, word for word. `?` asks for it.";
