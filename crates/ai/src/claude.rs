//! The Claude API: the official SDK, over a connection of ours.
//!
//! The SDK is young and changes often. What we count on is in the tests, so a release that breaks it does not
//! get in: nothing is sent but through our connection, never twice and never to another address, an answer has an
//! end, a message goes back as it came, and no request tells what machine it is from.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use anthropic::transport::{AttemptOptions, Body, HttpClient, TransportError, http};
use anthropic::types::beta::messages::{
    BetaMessageParam, BetaTool, BetaToolInputSchema, MessageCreateParams,
};
use anthropic::types::models::ModelListParams;
use anthropic::{CallError, Client, ClientBuilder, StreamError};
use http_body_util::{BodyExt as _, LengthLimitError, Limited};
use serde_json::json;
use url::Url;

use crate::answer::{Answer, MOST_TOKENS, Question, TOOL, TOOL_ABOUT};
use crate::endpoint::FoundModel;
use crate::network::{Network, why};
use crate::{Address, Broken, ProviderKey, Trouble};

/// The largest event of a stream, in bytes. The SDK allows 64 MiB, and several answers come at the same time.
const EVENT: usize = 1 << 20;
/// The largest answer, also in many small events.
const ANSWER: usize = 4 << 20;
/// For one answer from beginning to end, also if it never stops coming.
const WHOLE_ANSWER: Duration = Duration::from_secs(5 * 60);
/// As many models as one request can list.
const LISTED: i64 = 1000;

/// What the SDK tells of itself and of the machine: its version, the system, the processor, the version of Rust.
const TELLS_OF_THE_MACHINE: &str = "x-stainless-";

#[derive(Debug)]
pub(crate) struct Claude {
    client: Client,
    key: Option<ProviderKey>,
    /// Why the last request got no answer. The errors of the SDK would hide it. One question at a time goes
    /// through one of these.
    lost: Lost,
}

type Lost = Arc<Mutex<Option<Trouble>>>;

fn lock(lost: &Lost) -> MutexGuard<'_, Option<Trouble>> {
    lost.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Sends for the SDK, straight to the provider.
struct Straight {
    network: Network,
    lost: Lost,
}

impl HttpClient for Straight {
    async fn send(
        &self,
        request: http::Request<Body>,
        _: AttemptOptions,
    ) -> Result<http::Response<Body>, TransportError> {
        let (parts, body) = request.into_parts();
        // Whatever we ask is there as a whole.
        let bytes = body.try_into_bytes();
        let bytes = bytes.map_err(|_stream| TransportError::other("the request is a stream"))?;
        let request = http::Request::from_parts(parts, reqwest::Body::from(bytes));
        let request = reqwest::Request::try_from(request);
        let request = request.map_err(|_error| TransportError::other("the request is none"))?;
        *lock(&self.lost) = None;
        let answer = self.network.execute(request).await.map_err(|error| {
            *lock(&self.lost) = Some(why(&error));
            TransportError::connect(error)
        })?;
        let lost = Arc::clone(&self.lost);
        // The SDK counts what it reads as a whole, and each event, but not all events together.
        let answer = http::Response::from(answer).map(|body| Limited::new(body, ANSWER));
        let answer = answer.map(|body| {
            body.map_err(move |error| {
                if error.is::<LengthLimitError>() {
                    *lock(&lost) = Some(Trouble::BadAnswer);
                }
                error
            })
        });
        Ok(answer.map(Body::new))
    }
}

/// Takes off what nobody asked to be told.
struct Quiet<C>(C);

impl<C: HttpClient> HttpClient for Quiet<C> {
    async fn send(
        &self,
        mut request: http::Request<Body>,
        options: AttemptOptions,
    ) -> Result<http::Response<Body>, TransportError> {
        let headers = request.headers_mut();
        let names: Vec<http::HeaderName> = headers.keys().cloned().collect();
        let telling = names.iter().filter(|name| {
            let name = name.as_str();
            name.starts_with(TELLS_OF_THE_MACHINE)
        });
        for name in telling {
            headers.remove(name);
        }
        let name = http::HeaderValue::from_static("zettel");
        headers.insert(http::header::USER_AGENT, name);
        // A library that writes headers into a log leaves out what is marked.
        if let Some(key) = headers.get_mut(http::header::AUTHORIZATION) {
            key.set_sensitive(true);
        }
        self.0.send(request, options).await
    }
}

/// A client that sends everything through `connection`, which decides what may be reached. It takes nothing
/// from the environment: a key that lies there by chance would be used for somebody else.
fn client(
    base: &Url,
    key: Option<&ProviderKey>,
    connection: impl HttpClient,
) -> Result<Client, Broken> {
    let builder = ClientBuilder::new()
        // The SDK adds it. Whoever copies an address from elsewhere often has it at the end.
        .base_url(base.as_str().trim_end_matches('/').trim_end_matches("/v1"))
        .http_client(Quiet(connection))
        // Whoever asks knows what a second time costs, and whether something was heard already.
        .max_retries(0)
        // The question would go along to wherever the first address says.
        .max_redirects(0)
        .max_event_bytes(EVENT)
        .max_response_bytes(ANSWER)
        .total_timeout(WHOLE_ANSWER);
    let builder = match key {
        Some(key) => builder.api_key(key.expose()),
        None => builder.without_auth(),
    };
    // What the error says could have the key in it.
    let client = builder.build();
    client.map_err(|_error| Trouble::KeyRefused.into())
}

impl Claude {
    pub(crate) fn new(address: &Address, key: Option<ProviderKey>) -> Result<Self, Broken> {
        let lost = Lost::default();
        let straight = Straight {
            network: Network::new(address)?,
            lost: Arc::clone(&lost),
        };
        Ok(Self {
            client: client(address.url(), key.as_ref(), straight)?,
            key,
            lost,
        })
    }

    pub(crate) async fn models(&self) -> Result<Vec<FoundModel>, Broken> {
        let all = ModelListParams::new().limit(LISTED);
        let list = self.client.models().list(all).await;
        let list = list.map_err(|error| self.broken(&error))?;
        let models = list.data.into_iter().map(|model| FoundModel {
            name: model.id,
            context_tokens: model
                .max_input_tokens
                .and_then(|tokens| u32::try_from(tokens).ok()),
            uses_tools: true,
        });
        Ok(models.collect())
    }

    pub(crate) async fn ask(&self, question: Question<'_>) -> Result<Answer, Broken> {
        let text = BetaMessageParam::user(question.text);
        let mut params = MessageCreateParams::new(question.model, [text], i64::from(MOST_TOKENS));
        if question.has_tool {
            params = params.add_tool(tool()?);
        }
        let messages = self.client.beta().messages();
        let stream = messages.create_stream(&params).accumulate().await;
        let stream = stream.map_err(|error| self.broken(&error))?;
        let message = stream.final_message().await;
        let message = message.map_err(|error| self.broken_off(&error))?;
        Ok(Answer {
            text: message.text(),
            called_the_tool: message.tool_uses().any(|call| call.name == TOOL),
        })
    }

    fn broken(&self, error: &CallError) -> Broken {
        match error {
            CallError::Api(refusal) => {
                let status = refusal.status().as_u16();
                Broken::of_status(status, refusal.message(), self.key.as_ref())
            }
            CallError::Timeout(_) | CallError::Connection(_) => self.why_lost(),
            CallError::Request(_) | CallError::Decode(_) | CallError::Other(_) | _ => {
                Trouble::BadAnswer.into()
            }
        }
    }

    /// The same once an answer has begun.
    fn broken_off(&self, error: &StreamError) -> Broken {
        match error {
            StreamError::Event(event) => {
                let said = Broken::of_status(500, event.message(), self.key.as_ref());
                if event.is_retryable() {
                    return Broken {
                        trouble: Trouble::Busy,
                        ..said
                    };
                }
                said
            }
            StreamError::Timeout(_) | StreamError::Connection(_) => self.why_lost(),
            StreamError::Decode(_) | StreamError::Other(_) | _ => Trouble::BadAnswer.into(),
        }
    }

    fn why_lost(&self) -> Broken {
        let lost = *lock(&self.lost);
        lost.unwrap_or(Trouble::NotReached).into()
    }
}

fn tool() -> Result<BetaTool, Broken> {
    let schema = json!({
        "type": "object",
        "properties": { "word": { "type": "string" } },
        "required": ["word"],
    });
    let schema = BetaToolInputSchema::try_from(schema);
    let schema = schema.map_err(|_error| Trouble::BadAnswer)?;
    Ok(BetaTool::new(TOOL, schema).description(TOOL_ABOUT))
}

#[cfg(test)]
#[path = "claude_tests.rs"]
mod tests;
