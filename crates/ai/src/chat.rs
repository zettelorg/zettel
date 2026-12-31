//! A question with what was said before it, for a model that may look things up.
//!
//! It is one call to a provider: whoever asks runs what the model wants to have looked up, and calls again with
//! what came of it. What a model wrote goes back to it exactly as it came ([`Round`]): a provider can refuse
//! its own thinking if anything around it is another.

use std::fmt;

use serde_json::Value;

use crate::{claude, compatible};

/// Something that a model may call.
#[derive(Debug, Clone, PartialEq)]
pub struct Tool {
    pub name: &'static str,
    /// What it does and when to use it, for the model.
    pub about: &'static str,
    /// Its arguments, as a JSON Schema of an object.
    pub input: Value,
}

/// Whether a model may call a tool in this answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Calls {
    Allowed,
    /// It has to answer with what it knows. The tools stay in the request, because what was said before names them.
    NotNow,
}

/// One thing that was said, in the order of the conversation.
#[derive(Debug, Clone, Copy)]
pub enum Said<'a> {
    Question(&'a str),
    /// An answer of an earlier question, as text alone.
    Answer(&'a str),
    /// What the model wrote before it called tools.
    Round(&'a Round),
    /// What came of all the calls of the round before.
    Results(&'a [CallResult]),
}

#[derive(Debug, Clone, Copy)]
pub struct Chat<'a> {
    pub model: &'a str,
    /// What the model is told before everything else.
    pub system: Option<&'a str>,
    pub said: &'a [Said<'a>],
    pub tools: &'a [Tool],
    pub calls: Calls,
    /// The most that it may write, its thinking included.
    pub most_tokens: u32,
}

/// The model wants a tool to be called. `Debug` shows only which one.
#[derive(Clone, PartialEq)]
pub struct Call {
    pub id: String,
    pub name: String,
    /// `null` for what is no JSON.
    pub input: Value,
}

impl fmt::Debug for Call {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Call({})", self.name)
    }
}

/// What came of a call. `Debug` does not show it: it is what is on pages.
#[derive(Clone, PartialEq, Eq)]
pub struct CallResult {
    /// Of the call.
    pub id: String,
    pub text: String,
    pub went: Went,
}

impl fmt::Debug for CallResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CallResult({:?})", self.went)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Went {
    Well,
    Wrong,
}

/// Why the model stopped writing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Done,
    /// It waits for what its calls come to.
    Calls,
    /// It wrote as much as it may.
    CutOff,
    /// It, or its provider, would not answer.
    Declined,
}

/// What a provider says that a call took, in tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Used {
    /// Read anew, not from what the provider had kept of an earlier call.
    pub input: u32,
    /// Read from that.
    pub cached: u32,
    pub output: u32,
}

/// What a model wrote in one call, to give it back. Only the provider that sent it reads all of it.
#[derive(Clone, Default)]
pub struct Round {
    pub(crate) text: String,
    pub(crate) calls: Vec<Call>,
    pub(crate) native: Native,
}

/// It in the words of its protocol. The kind of a connection can be changed between two calls: then its text and its
/// calls go on, and nothing else.
#[derive(Clone)]
pub(crate) enum Native {
    Claude(Box<claude::Written>),
    Compatible(compatible::Extra),
}

impl Default for Native {
    fn default() -> Self {
        Self::Compatible(compatible::Extra::default())
    }
}

impl fmt::Debug for Round {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Round({:?})", self.calls)
    }
}

impl Round {
    /// How many bytes it has, about, for whoever counts what a request weighs. Its thinking is among them: it goes back
    /// with everything else.
    #[must_use]
    pub fn weight(&self) -> usize {
        let calls = self.calls.iter();
        let calls = calls.map(|call| call.name.len() + call.input.to_string().len());
        let shown = self.text.len() + calls.sum::<usize>();
        match &self.native {
            Native::Claude(written) => {
                serde_json::to_vec(written).map_or(shown, |all| all.len().max(shown))
            }
            Native::Compatible(extra) => shown + extra.weight(),
        }
    }
}

/// The answer to one call.
#[derive(Debug, Clone)]
pub struct Heard {
    pub end: End,
    /// `None` if the provider does not say it.
    pub used: Option<Used>,
    pub round: Round,
    /// How much it was allowed to write: less than was asked for, if the model takes no more.
    pub most_tokens: u32,
}

impl Heard {
    /// What it wants to have looked up. Only for [`End::Calls`]: after any other end a call can be half of one.
    #[must_use]
    pub fn calls(&self) -> &[Call] {
        &self.round.calls
    }

    /// All that it wrote for somebody to read.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.round.text
    }
}

/// A number of a provider that is none, or is too large, is the nearest that can be.
pub(crate) fn count(tokens: i64) -> u32 {
    u32::try_from(tokens.max(0)).unwrap_or(u32::MAX)
}

#[cfg(test)]
#[path = "chat_tests.rs"]
mod tests;
