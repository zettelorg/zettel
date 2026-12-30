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
    standing: Standing,
}

/// What can become of a call, as far as that is known before its route is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standing {
    /// The route decides.
    Open,
    /// No call of this tool does anything with the token of this caller. The route is asked all the same:
    /// it is what writes down that a program tried, and it has to refuse.
    InVain,
}

impl Approval {
    pub(crate) fn new(tool: &str, said: &str, standing: Standing) -> Self {
        Self {
            tool: tool.into(),
            said: said.into(),
            truth: Arc::default(),
            standing,
        }
    }

    /// Whether the token of the caller is not enough for this tool, whatever the call is about. The route
    /// would not always know: it refuses a change of who reads a page only where there is one. Whoever lets
    /// callers in has to refuse this one, and write down that it was tried, as for every other tool that a
    /// token may not use.
    #[must_use]
    pub fn is_in_vain(&self) -> bool {
        self.standing == Standing::InVain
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

const DESTINATION: &str = "destination";
const CONSEQUENCE: &str = "consequence";

/// Every name that the argument has.
pub(crate) const LINES: [&str; 2] = [DESTINATION, CONSEQUENCE];

/// What the argument is called. `None` for a tool that only reads. See [`about`].
pub(crate) fn argument(effect: Effect) -> Option<&'static str> {
    match effect {
        Effect::Read => None,
        Effect::Add | Effect::Change => Some(DESTINATION),
        Effect::Share | Effect::Destroy => Some(CONSEQUENCE),
    }
}

/// What a model is told about the argument of a tool with this effect.
pub(crate) fn about(effect: Effect) -> String {
    let example = match effect {
        Effect::Read | Effect::Add | Effect::Change => {
            "Read by 5 people, 1 of them a guest: Family / Recipes"
        }
        Effect::Share | Effect::Destroy => "For good. Read by 3 people. Page: Family / Taxes",
    };
    format!(
        "The server's line about what this does, such as `{example}`. Leave it out to get it, then call again with it, \
         word for word"
    )
}
