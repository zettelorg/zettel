use std::sync::{Arc, Mutex};

use anthropic::transport::{Body, TransportError, client_fn, http};
use anthropic::types::beta::messages::{BetaMessage, BetaMessageParam, MessageCreateParams};
use proptest::prelude::*;
use serde_json::{Value, json};

use super::*;
use crate::took::Piece;

const BASE: &str = "https://models.example.org/of/ours";
const KEY: &str = "sk-made-up-0123456789";

/// One request, as it leaves the SDK.
#[derive(Debug, Clone)]
struct Sent {
    address: String,
    headers: http::HeaderMap,
}

/// A provider that always answers the same, and what it was asked.
#[derive(Debug, Clone, Default)]
struct Provider {
    status: http::StatusCode,
    headers: Vec<(http::HeaderName, &'static str)>,
    answer: String,
    sent: Arc<Mutex<Vec<Sent>>>,
}

impl Provider {
    fn streams(events: &[Value]) -> Self {
        let event = |event: &Value| {
            let name = event["type"].as_str().unwrap();
            format!("event: {name}\ndata: {event}\n\n")
        };
        Self {
            headers: vec![(http::header::CONTENT_TYPE, "text/event-stream")],
            answer: events.iter().map(event).collect(),
            ..Self::default()
        }
    }

    fn refuses(status: u16, headers: Vec<(http::HeaderName, &'static str)>) -> Self {
        Self {
            status: http::StatusCode::from_u16(status).unwrap(),
            headers,
            ..Self::default()
        }
    }

    fn answer(&self, request: &http::Request<Body>) -> http::Response<String> {
        self.sent.lock().unwrap().push(Sent {
            address: request.uri().to_string(),
            headers: request.headers().clone(),
        });
        let mut response = http::Response::builder().status(self.status);
        for (name, value) in &self.headers {
            response = response.header(name, *value);
        }
        response.body(self.answer.clone()).unwrap()
    }

    fn client(&self) -> Client {
        let provider = self.clone();
        let connection = client_fn(move |request: http::Request<Body>, _| async move {
            Ok::<_, TransportError>(provider.answer(&request))
        });
        let key = ProviderKey::new(KEY.to_owned());
        client(&Url::parse(BASE).unwrap(), Some(&key), connection).unwrap()
    }

    fn sent(&self) -> Vec<Sent> {
        self.sent.lock().unwrap().clone()
    }
}

fn question() -> MessageCreateParams {
    MessageCreateParams::new("a-model", [BetaMessageParam::user("Who has the key?")], 100)
}

async fn ask(client: &Client) -> Result<BetaMessage, String> {
    let messages = client.beta().messages();
    let stream = messages.create_stream(question()).accumulate().await;
    let stream = stream.map_err(|error| format!("{error:?}"))?;
    let message = stream.final_message().await;
    message.map_err(|error| format!("{error:?}"))
}

fn begins() -> Value {
    json!({ "type": "message_start", "message": {
        "id": "msg_1", "type": "message", "role": "assistant", "model": "a-model", "content": [],
        "stop_reason": null, "stop_sequence": null,
        "usage": { "input_tokens": 9, "output_tokens": 1 },
    } })
}

fn block(index: usize, block: Value, deltas: &[Value]) -> Vec<Value> {
    let mut events =
        vec![json!({ "type": "content_block_start", "index": index, "content_block": block })];
    events.extend(
        deltas
            .iter()
            .map(|delta| json!({ "type": "content_block_delta", "index": index, "delta": delta })),
    );
    events.push(json!({ "type": "content_block_stop", "index": index }));
    events
}

fn ends(stop: &str) -> [Value; 2] {
    [
        json!({
            "type": "message_delta", "delta": { "stop_reason": stop, "stop_sequence": null },
            "usage": { "output_tokens": 42 },
        }),
        json!({ "type": "message_stop" }),
    ]
}

/// The provider refuses its own thinking if anything before it is not as it was, and new kinds of blocks come
/// without a warning.
#[tokio::test]
async fn a_message_goes_back_as_it_came() {
    let thinking = json!({ "type": "thinking", "thinking": "", "signature": "", "new": 7 });
    let unknown = json!({ "type": "of_next_year", "z": { "b": 1, "a": [2.50, "ü"] }, "a": null });
    let call = json!({ "type": "tool_use", "id": "toolu_1", "name": "search_pages", "input": {} });
    let signed = json!({ "type": "signature_delta", "signature": "c2lnbmVk" });
    let part = |json: &str| json!({ "type": "input_json_delta", "partial_json": json });
    let arguments = [part(r#"{"text":"boi"#), part(r#"ler","after":null}"#)];
    let events: Vec<_> = [begins()]
        .into_iter()
        .chain(block(0, thinking, &[signed]))
        .chain(block(1, unknown.clone(), &[]))
        .chain(block(2, call, &arguments))
        .chain(ends("tool_use"))
        .collect();
    let message = ask(&Provider::streams(&events).client()).await.unwrap();
    let next = question().add_message(message);
    let next = serde_json::to_string(&next).unwrap();
    for expected in [
        r#""signature":"c2lnbmVk""#.to_owned(),
        r#""new":7"#.to_owned(),
        // Its fields in the order in which they came.
        r#"{"type":"of_next_year","z":{"b":1,"a":[2.5,"ü"]},"a":null}"#.to_owned(),
        r#""input":{"text":"boiler","after":null}"#.to_owned(),
    ] {
        assert!(next.contains(&expected), "{expected} is not in {next}");
    }
}

#[tokio::test]
async fn everything_goes_to_our_address_and_the_key_is_marked_as_a_secret() {
    let events: Vec<_> = [begins()].into_iter().chain(ends("end_turn")).collect();
    let provider = Provider::streams(&events);
    let client = provider.client();
    ask(&client).await.unwrap();
    let sent = provider.sent();
    let addresses: Vec<_> = sent.iter().map(|sent| sent.address.as_str()).collect();
    assert_eq!(addresses.len(), 1);
    assert!(addresses[0].starts_with(BASE), "{addresses:?}");
    let key = &sent[0].headers[http::header::AUTHORIZATION];
    assert!(key.to_str().unwrap().ends_with(KEY));
    assert!(!format!("{sent:?} {client:?}").contains(KEY));
    assert!(!format!("{:?}", ProviderKey::new(KEY.to_owned())).contains(KEY));
}

/// Whoever answers gets what is needed for the answer. The SDK would add its version, the system, the processor
/// and the version of Rust.
#[tokio::test]
async fn nothing_tells_what_machine_a_request_is_from() {
    let events: Vec<_> = [begins()].into_iter().chain(ends("end_turn")).collect();
    let provider = Provider::streams(&events);
    let client = provider.client();
    ask(&client).await.unwrap();
    // It gets no list, but the request has gone out.
    drop(client.models().list(ModelListParams::new()).await);
    let sent = provider.sent();
    assert_eq!(sent.len(), 2);
    let needed = [
        "accept",
        "anthropic-version",
        "authorization",
        "content-type",
        "user-agent",
    ];
    for request in sent {
        for (name, value) in &request.headers {
            assert!(needed.contains(&name.as_str()), "{name}: {value:?}");
        }
        assert_eq!(request.headers[http::header::USER_AGENT], "zettel");
        assert!(request.headers[http::header::AUTHORIZATION].is_sensitive());
        let all = format!("{:?}", request.headers).to_lowercase();
        for telling in [
            std::env::consts::OS,
            "rust",
            "stainless",
            "x64",
            "x86",
            "arm",
        ] {
            assert!(!all.contains(telling), "{telling}: {all}");
        }
    }
}

/// An address is often copied with what the SDK adds by itself.
#[test]
fn the_version_in_an_address_is_not_doubled() {
    for base in [
        "https://models.example.org",
        "https://models.example.org/v1",
    ] {
        let connection = client_fn(|_: http::Request<Body>, _| async {
            Err::<http::Response<String>, _>(TransportError::other("nobody is there"))
        });
        let client = client(&Url::parse(base).unwrap(), None, connection).unwrap();
        assert_eq!(
            client.base_url().trim_end_matches('/'),
            "https://models.example.org"
        );
    }
}

/// Once, whatever comes back: a second time costs again, and another address is not the one that was agreed to.
#[tokio::test]
async fn nothing_is_sent_twice_or_elsewhere() {
    let elsewhere = vec![(http::header::LOCATION, "https://elsewhere.example.org/")];
    for (status, headers) in [
        (307, elsewhere),
        (429, vec![]),
        (500, vec![]),
        (529, vec![]),
    ] {
        let provider = Provider::refuses(status, headers);
        let error = ask(&provider.client()).await.unwrap_err();
        assert_eq!(provider.sent().len(), 1, "{status}: {error}");
        assert!(!error.contains(KEY), "{error}");
    }
}

#[tokio::test]
async fn an_event_without_an_end_is_given_up() {
    let text = json!({ "type": "text", "text": "" });
    let delta = |bytes: usize| json!({ "type": "text_delta", "text": "x".repeat(bytes) });
    let with = async |delta: Value| {
        let events = [begins()]
            .into_iter()
            .chain(block(0, text.clone(), &[delta]));
        let events: Vec<_> = events.chain(ends("end_turn")).collect();
        ask(&Provider::streams(&events).client()).await
    };
    let message = with(delta(EVENT / 2)).await.unwrap();
    assert_eq!(message.text().len(), EVENT / 2);
    assert!(with(delta(EVENT)).await.is_err());
}

/// A connection that breaks is no answer, however much of it has come.
#[tokio::test]
async fn half_an_answer_is_none() {
    let text = json!({ "type": "text", "text": "Ana has it" });
    let events: Vec<_> = [begins()].into_iter().chain(block(0, text, &[])).collect();
    assert!(ask(&Provider::streams(&events).client()).await.is_err());
}

/// The answer to one question, from a provider whose bytes arrive in pieces of these sizes, and end after `end` of them.
fn cut(text: &str, sizes: &[usize], end: usize) -> Result<(String, crate::chat::Heard), Broken> {
    let delta = |piece: &str| json!({ "type": "text_delta", "text": piece });
    let halves = text.split_at(text.floor_char_boundary(text.len() / 2));
    let call = json!({ "type": "tool_use", "id": "toolu_1", "name": "search_pages", "input": {} });
    let part = json!({ "type": "input_json_delta", "partial_json": "{\"words\":\"é\"}" });
    let empty = json!({ "type": "text", "text": "" });
    let events: Vec<_> = [begins()]
        .into_iter()
        .chain(block(0, empty, &[delta(halves.0), delta(halves.1)]))
        .chain(block(1, call, &[part]))
        .chain(ends("tool_use"))
        .collect();
    let whole = Provider::streams(&events).answer.into_bytes();
    let whole = whole[..end.min(whole.len())].to_vec();
    let sizes = sizes.to_vec();
    let connection = client_fn(move |_: http::Request<Body>, _| {
        let (whole, sizes) = (whole.clone(), sizes.clone());
        async move {
            let mut pieces = Vec::new();
            let mut rest = whole.as_slice();
            for size in sizes.into_iter().cycle() {
                if rest.is_empty() {
                    break;
                }
                let (piece, more) = rest.split_at(size.min(rest.len()));
                pieces.push(Ok::<_, std::io::Error>(piece.to_vec()));
                rest = more;
            }
            let body = Body::from_stream(futures_util::stream::iter(pieces));
            let answer = http::Response::builder().header("content-type", "text/event-stream");
            Ok::<_, TransportError>(answer.body(body).unwrap())
        }
    });
    let claude = Claude {
        client: client(&Url::parse(BASE).unwrap(), None, connection).unwrap(),
        key: None,
        lost: Lost::default(),
    };
    let chat = crate::chat::Chat {
        model: "a-model",
        system: None,
        said: &[crate::chat::Said::Question("When?")],
        tools: &[],
        calls: crate::chat::Calls::Allowed,
        most_tokens: 100,
    };
    let mut heard = String::new();
    let mut hear = |piece: Piece<'_>| {
        if let Piece::Text(text) = piece {
            heard.push_str(text);
        }
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    let answer = runtime.unwrap().block_on(claude.chat(&chat, &mut hear))?;
    Ok((heard, answer))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// As for chat completions, with the code of the SDK in between.
    #[test]
    fn an_answer_is_the_same_wherever_it_is_cut(
        text in "[a-zé \n👩]{1,40}",
        sizes in prop::collection::vec(1_usize..60, 1..20),
        early in 0_usize..600,
    ) {
        let (heard, answer) = cut(&text, &sizes, usize::MAX).unwrap();
        prop_assert_eq!(&heard, &text);
        prop_assert_eq!(answer.text(), &text);
        prop_assert_eq!(&answer.calls()[0].input, &json!({ "words": "é" }));
        // The shortest of these streams has more bytes before its end than this.
        prop_assert!(cut(&text, &sizes, early).is_err());
    }
}
