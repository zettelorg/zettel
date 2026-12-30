//! What a request that a tool makes says about the tool. The server reads it where it lets the request in, and writes
//! down what a program changed or tried under the name that the program used.

use std::sync::Arc;

use zettel_api::TokenActivityId;

/// Goes along with every request of a tool, in its extensions.
#[derive(Debug, Clone)]
pub struct ToolCall {
    tool: Arc<str>,
    standing: Standing,
    line: TokenActivityId,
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

impl ToolCall {
    pub(crate) fn new(tool: &str, standing: Standing) -> Self {
        Self {
            tool: tool.into(),
            standing,
            line: TokenActivityId::generate(),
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

    /// The line about this call in the list of what programs changed. A call is one thing that its program did, however
    /// often the request for it has to be sent.
    #[must_use]
    pub fn line(&self) -> TokenActivityId {
        self.line
    }

    /// The tool that was called. Two of them can be the same route.
    #[must_use]
    pub fn tool(&self) -> &str {
        &self.tool
    }
}
