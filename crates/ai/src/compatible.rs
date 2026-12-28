//! Chat completions, as `OpenAI` has them and many others understand them: `OpenRouter`, Azure, Ollama, vLLM,
//! LM Studio, `LiteLLM`. They differ in small things, so nothing is expected that is not needed.

use reqwest::{RequestBuilder, Response, header};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::answer::{Answer, MOST_TOKENS, Question, TOOL, TOOL_ABOUT};
use crate::endpoint::FoundModel;
use crate::events::Lines;
use crate::network::{Network, why};
use crate::{Address, Broken, ProviderKey, Trouble};

/// The largest list of models, in bytes.
const LIST: usize = 4 << 20;
/// How much of a refusal is read.
const REFUSAL: usize = 64 << 10;

/// What the most tokens of an answer are called. `OpenAI` takes only the first by now, and older programs know only
/// the second.
const LIMITS: [&str; 2] = ["max_completion_tokens", "max_tokens"];

#[derive(Debug)]
pub(crate) struct Compatible {
    address: Address,
    key: Option<ProviderKey>,
    network: Network,
}

#[derive(Deserialize)]
struct List {
    data: Vec<Listed>,
}

/// Only the name is there everywhere. How much a model reads has three names.
#[derive(Deserialize)]
struct Listed {
    id: String,
    #[serde(default, alias = "context_window", alias = "max_model_len")]
    context_length: Option<Value>,
}

/// One event of an answer.
#[derive(Deserialize)]
struct Chunk {
    #[serde(default)]
    choices: Vec<Choice>,
    /// Some report a failure in the middle of an answer that began well.
    #[serde(default)]
    error: Option<Value>,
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
    tool_calls: Option<Vec<Call>>,
}

#[derive(Deserialize)]
struct Call {
    #[serde(default)]
    function: Option<Function>,
}

#[derive(Deserialize)]
struct Function {
    #[serde(default)]
    name: Option<String>,
}

impl Compatible {
    pub(crate) fn new(address: &Address, key: Option<ProviderKey>) -> Result<Self, Broken> {
        // Otherwise the error would come with the request, and have the header in it.
        let is_sendable = |key: &ProviderKey| {
            header::HeaderValue::from_str(&format!("Bearer {}", key.expose())).is_ok()
        };
        if !key.iter().all(is_sendable) {
            return Err(Trouble::KeyRefused.into());
        }
        Ok(Self {
            network: Network::new(address)?,
            address: address.clone(),
            key,
        })
    }

    pub(crate) async fn models(&self) -> Result<Vec<FoundModel>, Broken> {
        let request = self.network.get(self.address.below("models"));
        let answer = self.send(request).await?;
        let list = read(answer, LIST).await?;
        let list: List = serde_json::from_slice(&list).map_err(|_error| Trouble::BadAnswer)?;
        let models = list.data.into_iter().map(|model| FoundModel {
            name: model.id,
            context_tokens: model.context_length.as_ref().and_then(tokens),
            uses_tools: false,
        });
        Ok(models.collect())
    }

    pub(crate) async fn ask(&self, question: Question<'_>) -> Result<Answer, Broken> {
        let [today, before] = LIMITS;
        match self.ask_with(question, today).await {
            Err(broken) if does_not_know(&broken, today) => self.ask_with(question, before).await,
            answer => answer,
        }
    }

    async fn ask_with(&self, question: Question<'_>, limit: &str) -> Result<Answer, Broken> {
        let mut body = json!({
            "model": question.model,
            "messages": [{ "role": "user", "content": question.text }],
            "stream": true,
        });
        body[limit] = MOST_TOKENS.into();
        if question.has_tool {
            let parameters = json!({
                "type": "object",
                "properties": { "word": { "type": "string" } },
                "required": ["word"],
            });
            let tool = json!({ "name": TOOL, "description": TOOL_ABOUT, "parameters": parameters });
            body["tools"] = json!([{ "type": "function", "function": tool }]);
        }
        let request = self.network.post(self.address.below("chat/completions"));
        let request = request
            .header(header::ACCEPT, "text/event-stream")
            .json(&body);
        let mut stream = self.send(request).await?;
        let (mut lines, mut reading) = (Lines::default(), Reading::default());
        while !reading.is_over {
            let piece = stream.chunk().await;
            let Some(piece) = piece.map_err(|error| why(&error))? else {
                if let Some(data) = lines.end()? {
                    self.take(&mut reading, &data)?;
                }
                break;
            };
            for data in lines.take(&piece)? {
                self.take(&mut reading, &data)?;
            }
        }
        reading.answer()
    }

    fn take(&self, reading: &mut Reading, data: &str) -> Result<(), Broken> {
        let Err(failure) = reading.take(data) else {
            return Ok(());
        };
        let said = failure.as_ref().and_then(message);
        let broken = Broken::of_status(200, said, self.key.as_ref());
        Err(broken)
    }

    /// The answer to a request, if it is a success.
    async fn send(&self, mut request: RequestBuilder) -> Result<Response, Broken> {
        if let Some(key) = &self.key {
            request = request.bearer_auth(key.expose());
        }
        let request = request.build().map_err(|_error| Trouble::BadAnswer)?;
        let sent = self.network.execute(request).await;
        let answer = sent.map_err(|error| why(&error))?;
        let status = answer.status().as_u16();
        if answer.status().is_success() {
            return Ok(answer);
        }
        // Without its words it is a refusal all the same.
        let words = read(answer, REFUSAL).await.unwrap_or_default();
        let words: Value = serde_json::from_slice(&words).unwrap_or_default();
        Err(Broken::of_status(
            status,
            message(&words),
            self.key.as_ref(),
        ))
    }
}

/// What has come of an answer.
#[derive(Debug, Default)]
struct Reading {
    answer: Answer,
    has_begun: bool,
    /// The provider has said that this is all.
    is_over: bool,
    is_finished: bool,
}

impl Reading {
    /// Fails with what the provider sent in place of an answer, if that is JSON.
    fn take(&mut self, data: &str) -> Result<(), Option<Value>> {
        if data == "[DONE]" {
            self.is_over = true;
            return Ok(());
        }
        let chunk: Chunk = serde_json::from_str(data).map_err(|_error| None)?;
        if let Some(error) = chunk.error.filter(|error| !error.is_null()) {
            return Err(Some(json!({ "error": error })));
        }
        self.has_begun = true;
        for choice in chunk.choices {
            self.answer.text += choice.delta.content.as_deref().unwrap_or_default();
            let calls = choice.delta.tool_calls.into_iter().flatten();
            let mut names = calls.filter_map(|call| call.function?.name);
            self.answer.called_the_tool |= names.any(|name| name == TOOL);
            self.is_finished |= choice.finish_reason.is_some();
        }
        Ok(())
    }

    /// Half an answer is none.
    fn answer(self) -> Result<Answer, Broken> {
        if self.has_begun && (self.is_finished || self.is_over) {
            Ok(self.answer)
        } else {
            Err(Trouble::BadAnswer.into())
        }
    }
}

fn does_not_know(broken: &Broken, name: &str) -> bool {
    let said = broken.said.as_deref().unwrap_or_default();
    broken.trouble == Trouble::Refused && said.contains(name)
}

/// The words of a refusal: `{"error": {"message": …}}`, `{"error": …}` or `{"message": …}`.
fn message(refusal: &Value) -> Option<&str> {
    let error = &refusal["error"];
    let places = [&error["message"], error, &refusal["message"]];
    places.into_iter().find_map(Value::as_str)
}

/// A number, or a text that is one.
fn tokens(value: &Value) -> Option<u32> {
    let number = value.as_u64().or_else(|| value.as_str()?.parse().ok())?;
    u32::try_from(number).ok().filter(|number| *number > 0)
}

async fn read(mut answer: Response, most: usize) -> Result<Vec<u8>, Broken> {
    let mut all = Vec::new();
    while let Some(piece) = answer.chunk().await.map_err(|error| why(&error))? {
        if all.len() + piece.len() > most {
            return Err(Trouble::BadAnswer.into());
        }
        all.extend_from_slice(&piece);
    }
    Ok(all)
}

#[cfg(test)]
#[path = "compatible_tests.rs"]
mod tests;
