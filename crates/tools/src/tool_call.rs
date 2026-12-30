//! What a request that a tool makes says about the call. The server reads it where it lets the request in, and writes
//! down what a program changed or tried as one line for one call.

use std::sync::Arc;

use zettel_api::TokenActivityId;

/// Goes along with every request of a tool, in its extensions.
#[derive(Debug, Clone)]
pub struct ToolCall {
    tool: Arc<str>,
    line: TokenActivityId,
}

impl ToolCall {
    /// One for each call, whatever becomes of it, and not one for each request that it takes.
    pub(crate) fn new(tool: &str) -> Self {
        Self {
            tool: tool.into(),
            line: TokenActivityId::generate(),
        }
    }

    /// The line about this call in the list of what programs changed. A call is one thing that its program did, however
    /// often the request for it has to be sent.
    #[must_use]
    pub fn line(&self) -> TokenActivityId {
        self.line
    }

    /// The tool that was called. It has the name of its route.
    #[must_use]
    pub fn tool(&self) -> &str {
        &self.tool
    }
}
