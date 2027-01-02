//! Chat completions, as `OpenAI` has them and many others understand them: `OpenRouter`, Azure, Ollama, vLLM,
//! LM Studio, `LiteLLM`. They differ in small things, so nothing is expected that is not needed.

mod chat;
mod reading;
mod thoughts;
mod vectors;

use std::time::Duration;

use reqwest::{RequestBuilder, Response, header};
use serde::Deserialize;
use serde_json::Value;

use crate::endpoint::FoundModel;
use crate::network::{Network, why};
use crate::{Address, Broken, ProviderKey, Trouble};

pub(crate) use self::reading::Extra;

/// The largest list of models, in bytes.
const LIST: usize = 4 << 20;
/// How much of a refusal is read.
const REFUSAL: usize = 64 << 10;

#[derive(Debug)]
pub(crate) struct Compatible {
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
            key,
        })
    }

    pub(crate) async fn models(&self) -> Result<Vec<FoundModel>, Broken> {
        let request = self.network.get("models");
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

    /// The answer to a request, if it is a success.
    async fn send(&self, mut request: RequestBuilder) -> Result<Response, Broken> {
        if let Some(key) = &self.key {
            request = request.bearer_auth(key.expose());
        }
        let request = request.build().map_err(|_error| Trouble::BadAnswer)?;
        let sent = self.network.execute(request).await;
        let answer = sent.map_err(|error| error.why())?;
        let status = answer.status().as_u16();
        if answer.status().is_success() {
            return Ok(answer);
        }
        let wait = wait(answer.headers());
        // Without its words it is a refusal all the same.
        let words = read(answer, REFUSAL).await.unwrap_or_default();
        let words: Value = serde_json::from_slice(&words).unwrap_or_default();
        Err(Broken {
            wait,
            ..Broken::of_status(status, message(&words), self.key.as_ref())
        })
    }
}

/// How long it asks to be left alone, in seconds. Nobody who is asked for a text says a date.
fn wait(headers: &header::HeaderMap) -> Option<Duration> {
    let seconds = headers.get(header::RETRY_AFTER)?.to_str().ok()?;
    Some(Duration::from_secs(u64::from(
        seconds.trim().parse::<u32>().ok()?,
    )))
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
