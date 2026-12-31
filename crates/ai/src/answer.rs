//! What is asked for a check, and what came back, whichever protocol it was.

use serde_json::json;

use crate::chat::Tool;

/// One question without anything before it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Question<'a> {
    pub(crate) model: &'a str,
    pub(crate) text: &'a str,
    /// Whether the model is offered [`TOOL`].
    pub(crate) has_tool: bool,
}

impl Question<'_> {
    pub(crate) fn tools(&self) -> Vec<Tool> {
        let look_up = self.has_tool.then(|| Tool {
            name: TOOL,
            about: "Looks a word up in a dictionary.",
            input: json!({
                "type": "object",
                "properties": { "word": { "type": "string" } },
                "required": ["word"],
            }),
        });
        look_up.into_iter().collect()
    }
}

/// Enough for a few words after some thinking.
pub(crate) const MOST_TOKENS: u32 = 2_000;

/// A tool that does nothing, to see whether a model calls one.
pub(crate) const TOOL: &str = "look_up";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Answer {
    pub(crate) text: String,
    pub(crate) called_the_tool: bool,
}
