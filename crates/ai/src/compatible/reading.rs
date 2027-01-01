//! The events of a chat completion, put together again. Every program writes them a little differently.

use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::{Value, json};

use super::thoughts::Thoughts;
use crate::chat::{Call, End, Heard, Native, Round, Used, count};
use crate::{Broken, Trouble};

/// How many calls one answer may have. More than a few make no sense.
const MOST_CALLS: usize = 32;

/// What some providers send beside the text and the calls, and want to have back with them.
#[derive(Debug, Clone, Default)]
pub(crate) struct Extra {
    /// The thinking, from those that have a field of its own for it.
    pub(super) thought: Option<String>,
    /// By call: what signs it.
    of_calls: Vec<Option<Value>>,
}

impl Extra {
    /// How many bytes go back beside the text and the calls.
    pub(crate) fn weight(&self) -> usize {
        let signed = self.of_calls.iter().flatten();
        let signed = signed.map(|signed| signed.to_string().len());
        self.thought.as_ref().map_or(0, String::len) + signed.sum::<usize>()
    }

    #[cfg(test)]
    pub(crate) fn thinking(thought: String) -> Self {
        Self {
            thought: Some(thought),
            of_calls: Vec::new(),
        }
    }

    pub(super) fn of_call(&self, place: usize) -> Option<&Value> {
        self.of_calls.get(place)?.as_ref()
    }
}

#[derive(Deserialize)]
struct Chunk {
    #[serde(default)]
    choices: Vec<Choice>,
    /// Some report a failure in the middle of an answer that began well.
    #[serde(default)]
    error: Option<Value>,
    #[serde(default)]
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct Choice {
    #[serde(default)]
    delta: Delta,
    #[serde(default)]
    finish_reason: Option<String>,
}

#[derive(Default, Deserialize)]
struct Delta {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    refusal: Option<String>,
    #[serde(default)]
    reasoning_content: Option<String>,
    /// Its other name, whose text is only counted: nobody wants it back. A few send more than a text.
    #[serde(default)]
    reasoning: Option<Value>,
    #[serde(default)]
    tool_calls: Option<Vec<Piece>>,
}

/// A piece of a call. The first one has its id and its name, and the others go on with the arguments.
#[derive(Deserialize)]
struct Piece {
    #[serde(default)]
    index: Option<usize>,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    function: Option<Function>,
    #[serde(default)]
    extra_content: Option<Value>,
}

impl Piece {
    fn name(&self) -> Option<&str> {
        let name = self.function.as_ref()?.name.as_deref();
        name.filter(|name| !name.is_empty())
    }

    fn has_arguments(&self) -> bool {
        match self.function.as_ref().and_then(|it| it.arguments.as_ref()) {
            Some(Value::String(part)) => !part.trim().is_empty(),
            Some(Value::Null) | None => false,
            Some(Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_)) => true,
        }
    }
}

#[derive(Default, Deserialize)]
struct Function {
    #[serde(default)]
    name: Option<String>,
    /// Text with JSON in it. A few send the JSON itself.
    #[serde(default)]
    arguments: Option<Value>,
}

#[derive(Clone, Copy, Deserialize)]
struct Usage {
    #[serde(default)]
    prompt_tokens: i64,
    #[serde(default)]
    completion_tokens: i64,
    #[serde(default)]
    prompt_tokens_details: Option<Details>,
}

#[derive(Clone, Copy, Deserialize)]
struct Details {
    #[serde(default)]
    cached_tokens: Option<i64>,
}

impl From<Usage> for Used {
    fn from(usage: Usage) -> Self {
        let cached = usage.prompt_tokens_details;
        let cached = cached.and_then(|it| it.cached_tokens).unwrap_or(0).max(0);
        Self {
            input: count(usage.prompt_tokens.saturating_sub(cached)),
            cached: count(cached),
            output: count(usage.completion_tokens),
        }
    }
}

/// A call as far as it has come.
#[derive(Debug, Default)]
struct Coming {
    index: Option<usize>,
    id: String,
    name: String,
    arguments: String,
    signed: Option<Value>,
}

impl Coming {
    /// Whether `piece` goes on with this one, which is the last. Some give every call the same place, and
    /// others give none at all, so another id is another call.
    fn goes_on(&self, piece: &Piece) -> bool {
        let is_same_place = piece.index.is_none() || piece.index == self.index;
        let id = piece.id.as_deref().unwrap_or_default();
        // Without ids another name is another call, and so is the same one when this is whole. A few say it in every piece.
        let is_next = id.is_empty()
            && piece.name().is_some_and(|name| {
                let is_other = !self.name.is_empty() && name != self.name;
                is_other || (self.is_whole() && piece.has_arguments())
            });
        is_same_place && !is_next && (id.is_empty() || self.id.is_empty() || id == self.id)
    }

    /// Whether nothing is missing. Arguments that go on are no JSON before they end.
    fn is_whole(&self) -> bool {
        !self.name.is_empty() && serde_json::from_str::<IgnoredAny>(&self.arguments).is_ok()
    }

    fn add(&mut self, piece: Piece) {
        self.index = self.index.or(piece.index);
        if let Some(id) = piece.id.filter(|id| !id.is_empty()) {
            self.id = id;
        }
        self.signed = piece.extra_content.or(self.signed.take());
        let function = piece.function.unwrap_or_default();
        if self.name.is_empty() {
            self.name = function.name.unwrap_or_default();
        }
        match function.arguments {
            Some(Value::String(part)) => self.arguments += &part,
            Some(Value::Null) | None => {}
            Some(whole) => self.arguments = whole.to_string(),
        }
    }

    fn call(self, place: usize) -> (Call, Option<Value>) {
        // A tool without arguments is called with nothing by some.
        let arguments = Some(self.arguments.trim()).filter(|text| !text.is_empty());
        let input = arguments.map_or_else(|| Ok(json!({})), serde_json::from_str);
        let call = Call {
            id: match self.id {
                id if id.is_empty() => format!("call_{place}"),
                id => id,
            },
            name: self.name,
            input: input.unwrap_or_default(),
        };
        (call, self.signed)
    }
}

/// What has come of an answer.
#[derive(Debug, Default)]
pub(super) struct Reading {
    text: String,
    thoughts: Thoughts,
    thought: String,
    calls: Vec<Coming>,
    used: Option<Used>,
    /// How many bytes came that are no text for anybody, since somebody asked.
    quiet: usize,
    has_begun: bool,
    has_refused: bool,
    /// The provider has said that this is all.
    is_over: bool,
    finish: Option<String>,
}

impl Reading {
    pub(super) fn is_over(&self) -> bool {
        self.is_over
    }

    /// What the provider has said so far that the call took.
    pub(super) fn used(&self) -> Option<Used> {
        self.used
    }

    /// How many bytes of thinking and of calls have come since this was asked the last time.
    pub(super) fn take_quiet(&mut self) -> usize {
        std::mem::take(&mut self.quiet)
    }

    /// The text that this event adds. Fails with what the provider sent in place of an answer, if that is
    /// JSON.
    pub(super) fn take(&mut self, data: &str) -> Result<String, Option<Value>> {
        if data == "[DONE]" {
            self.is_over = true;
            return Ok(self.rest());
        }
        let chunk: Chunk = serde_json::from_str(data).map_err(|_error| None)?;
        if let Some(error) = chunk.error.filter(|error| !error.is_null()) {
            return Err(Some(json!({ "error": error })));
        }
        self.has_begun = true;
        self.used = chunk.usage.map(Used::from).or(self.used);
        let mut new = String::new();
        // One answer was asked for.
        if let Some(choice) = chunk.choices.into_iter().next() {
            // Some send an empty one with every event before the last: that is no end.
            let finish = choice.finish_reason.filter(|finish| !finish.is_empty());
            self.finish = finish.or(self.finish.take());
            new = self.add(choice.delta)?;
            if self.finish.is_some() {
                new += &self.rest();
            }
        }
        Ok(new)
    }

    /// What was held back because it could have been a thought, now that nothing more comes.
    fn rest(&mut self) -> String {
        let rest = self.thoughts.end();
        self.text += &rest;
        rest
    }

    fn add(&mut self, delta: Delta) -> Result<String, Option<Value>> {
        let thought = delta.reasoning_content.as_deref().unwrap_or_default();
        self.quiet += match &delta.reasoning {
            // Some send the same under both names.
            Some(Value::String(other)) => other.len().max(thought.len()),
            Some(_) | None => thought.len(),
        };
        self.thought += thought;
        self.has_refused |= delta.refusal.is_some_and(|words| !words.is_empty());
        for piece in delta.tool_calls.into_iter().flatten() {
            let is_new = !self.calls.last().is_some_and(|last| last.goes_on(&piece));
            if is_new && self.calls.len() >= MOST_CALLS {
                return Err(None);
            }
            if is_new {
                self.calls.push(Coming::default());
            }
            if let Some(call) = self.calls.last_mut() {
                let before = call.arguments.len();
                call.add(piece);
                self.quiet += call.arguments.len().saturating_sub(before);
            }
        }
        let content = delta.content.unwrap_or_default();
        let came = content.len();
        let new = self.thoughts.take(content);
        self.quiet += came.saturating_sub(new.len());
        self.text += &new;
        Ok(new)
    }

    /// Half an answer is none.
    pub(super) fn heard(self, most_tokens: u32) -> Result<Heard, Broken> {
        if !self.has_begun || !(self.finish.is_some() || self.is_over) {
            return Err(Trouble::BadAnswer.into());
        }
        let end = match self.finish.as_deref() {
            _ if self.has_refused => End::Declined,
            Some("content_filter") => End::Declined,
            Some("length") => End::CutOff,
            // Some call it a normal end.
            _ if !self.calls.is_empty() => End::Calls,
            _ => End::Done,
        };
        let calls = self.calls.into_iter().enumerate();
        let (calls, of_calls) = calls.map(|(place, call)| call.call(place)).unzip();
        let thought = Some(self.thought).filter(|thought| !thought.is_empty());
        Ok(Heard {
            end,
            used: self.used,
            round: Round {
                text: self.text,
                calls,
                native: Native::Compatible(Extra { thought, of_calls }),
            },
            most_tokens,
        })
    }
}

#[cfg(test)]
#[path = "reading_tests.rs"]
mod tests;
