//! A conversation as chat completions.

use reqwest::header;
use serde_json::{Value, json};
use tokio::time::timeout;

use super::reading::Reading;
use super::{Compatible, message};
use crate::chat::{CallResult, Calls, Chat, Heard, Native, Round, Said, Tool};
use crate::endpoint::SILENCE;
use crate::events::Lines;
use crate::fewer;
use crate::network::why;
use crate::took::{Piece, lost};
use crate::{Broken, Trouble};

/// The largest answer, in bytes on the way: each word comes in an event of some hundred bytes.
const ANSWER: usize = 32 << 20;

/// What the most tokens of an answer are called. `OpenAI` takes only the first by now, and older programs know only
/// the second.
const LIMITS: [&str; 2] = ["max_completion_tokens", "max_tokens"];

/// What asks for the count of the tokens at the end of a stream. An older program does not know it.
const COUNTS: &str = "stream_options";

/// What a program does not say about itself, and refuses when it does not know it.
#[derive(Debug, Clone, Copy)]
struct Dialect {
    /// What the most tokens of an answer are called.
    limit: &'static str,
    counts: bool,
}

impl Dialect {
    const NEWEST: Self = Self {
        limit: LIMITS[0],
        counts: true,
    };

    /// What to try after this refusal of an answer of so many tokens. `None` if it is about something else.
    fn after(self, refusal: &Broken, asked: u32) -> Option<Self> {
        // It knows the name of it well.
        if fewer::than(asked, refusal).is_some() {
            return None;
        }
        if self.counts && does_not_know(refusal, COUNTS) {
            return Some(Self {
                counts: false,
                ..self
            });
        }
        let is_newest = self.limit == LIMITS[0];
        (is_newest && does_not_know(refusal, self.limit)).then_some(Self {
            limit: LIMITS[1],
            ..self
        })
    }
}

fn does_not_know(broken: &Broken, name: &str) -> bool {
    let said = broken.said.as_deref().unwrap_or_default();
    broken.trouble == Trouble::Refused && said.contains(name)
}

impl Compatible {
    pub(crate) async fn chat(
        &self,
        chat: &Chat<'_>,
        hear: &mut (dyn FnMut(Piece<'_>) + Send),
    ) -> Result<Heard, Broken> {
        let mut dialect = Dialect::NEWEST;
        loop {
            // A refusal comes before the first word, so nothing is heard twice.
            let refusal = match self.chat_in(dialect, chat, hear).await {
                Err(refusal) => refusal,
                heard => return heard,
            };
            dialect = dialect.after(&refusal, chat.most_tokens).ok_or(refusal)?;
        }
    }

    async fn chat_in(
        &self,
        dialect: Dialect,
        chat: &Chat<'_>,
        hear: &mut (dyn FnMut(Piece<'_>) + Send),
    ) -> Result<Heard, Broken> {
        let request = self.network.post("chat/completions");
        let request = request.header(header::ACCEPT, "text/event-stream");
        let mut stream = self.send(request.json(&body(dialect, chat))).await?;
        let (mut lines, mut reading) = (Lines::of_at_most(ANSWER), Reading::default());
        while !reading.is_over() {
            let piece = timeout(SILENCE, stream.chunk()).await;
            let piece = piece.map_err(|_elapsed| Trouble::NotReached.into());
            let piece = piece.and_then(|piece| piece.map_err(|error| why(&error).into()));
            let Some(piece) = piece.inspect_err(|broken| lost(broken, hear))? else {
                if let Some(data) = lines.end()? {
                    self.hear(&mut reading, &data, hear)?;
                }
                break;
            };
            for data in lines.take(&piece)? {
                self.hear(&mut reading, &data, hear)?;
            }
        }
        reading.heard(chat.most_tokens)
    }

    fn hear(
        &self,
        reading: &mut Reading,
        data: &str,
        hear: &mut (dyn FnMut(Piece<'_>) + Send),
    ) -> Result<(), Broken> {
        match reading.take(data) {
            Ok(text) => {
                hear(Piece::Begun(reading.used()));
                hear(Piece::Quiet(reading.take_quiet()));
                if !text.is_empty() {
                    hear(Piece::Text(&text));
                }
                Ok(())
            }
            Err(failure) => {
                let said = failure.as_ref().and_then(message);
                Err(Broken::of_status(200, said, self.key.as_ref()))
            }
        }
    }
}

fn body(dialect: Dialect, chat: &Chat<'_>) -> Value {
    let system = chat.system.iter();
    let system = system.map(|text| json!({ "role": "system", "content": text }));
    let mut messages: Vec<Value> = system.collect();
    for said in chat.said {
        match said {
            Said::Question(text) => messages.push(json!({ "role": "user", "content": text })),
            Said::Answer(text) => messages.push(json!({ "role": "assistant", "content": text })),
            Said::Round(round) => messages.push(written(round)),
            Said::Results(results) => messages.extend(results.iter().map(result)),
        }
    }
    let mut body = json!({ "model": chat.model, "messages": messages, "stream": true });
    body[dialect.limit] = chat.most_tokens.into();
    if dialect.counts {
        body[COUNTS] = json!({ "include_usage": true });
    }
    if !chat.tools.is_empty() {
        body["tools"] = chat.tools.iter().map(tool).collect();
        if chat.calls == Calls::NotNow {
            body["tool_choice"] = "none".into();
        }
    }
    body
}

fn tool(tool: &Tool) -> Value {
    let function =
        json!({ "name": tool.name, "description": tool.about, "parameters": tool.input });
    json!({ "type": "function", "function": function })
}

fn result(result: &CallResult) -> Value {
    json!({ "role": "tool", "tool_call_id": result.id, "content": result.text })
}

/// What the model wrote, with what its provider wants to have back: nobody else is sent such a field, because
/// only who has sent one gets it.
fn written(round: &Round) -> Value {
    let extra = match &round.native {
        Native::Compatible(extra) => Some(extra),
        Native::Claude(_) => None,
    };
    let calls = round.calls.iter().enumerate().map(|(place, call)| {
        // One that wrote no JSON is told so in the result, and gets arguments back that can be read.
        let input = if call.input.is_null() {
            "{}".to_owned()
        } else {
            call.input.to_string()
        };
        let function = json!({ "name": call.name, "arguments": input });
        let mut sent = json!({ "id": call.id, "type": "function", "function": function });
        if let Some(signed) = extra.and_then(|extra| extra.of_call(place)) {
            sent["extra_content"] = signed.clone();
        }
        sent
    });
    let calls: Vec<Value> = calls.collect();
    let mut message = json!({ "role": "assistant", "content": round.text });
    if !calls.is_empty() {
        message["tool_calls"] = calls.into();
    }
    if let Some(thought) = extra.and_then(|extra| extra.thought.as_deref()) {
        message["reasoning_content"] = thought.into();
    }
    message
}
