//! What an MCP client wrote on one line, as far as whoever passes it on has to know.

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use serde_json::{Value, json};

/// Codes of JSON-RPC. The last one is for whoever implements a server.
const NOT_JSON: i32 = -32700;
const NO_REQUEST: i32 = -32600;
const NO_ANSWER: i32 = -32000;

const METHOD: &str = "mcp-method";
const NAME: &str = "mcp-name";
pub(super) const VERSION: &str = "mcp-protocol-version";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Message {
    /// To be passed on, and answered if it has an id.
    Pass(Passed),
    /// The client does not want the answer to this request any more.
    Cancel(String),
    /// Nothing to do: an answer to a question that the server never asks.
    Nothing,
    /// What to answer instead of passing it on.
    Wrong(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Passed {
    /// The id as JSON. `None` for a notification, which has no answer.
    pub(super) id: Option<String>,
    pub(super) headers: Vec<(&'static str, String)>,
    pub(super) kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// Its answer says which version of the protocol both speak from now on.
    First,
    /// It calls a tool, which may change something.
    Call,
    /// It only reads.
    Other,
}

impl Message {
    /// `agreed` is the version that the first answer named. Later versions of the protocol have it in each
    /// request instead.
    pub(super) fn read(line: &[u8], agreed: Option<&str>) -> Self {
        let Ok(message) = serde_json::from_slice::<Value>(line) else {
            return Self::Wrong(failure("null", NOT_JSON, "this line is not JSON"));
        };
        let id = message.get("id").map(Value::to_string);
        let Some(method) = message["method"].as_str() else {
            let is_answer = message.get("result").or(message.get("error")).is_some();
            return if is_answer {
                Self::Nothing
            } else {
                let id = id.as_deref().unwrap_or("null");
                Self::Wrong(failure(id, NO_REQUEST, "each line is one request"))
            };
        };
        if method == "notifications/cancelled" {
            return Self::Cancel(message["params"]["requestId"].to_string());
        }
        let own = message["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"].as_str();
        let version = own.or(agreed).map(|version| (VERSION, header(version)));
        let name = name(method, &message["params"]).map(|name| (NAME, header(name)));
        let mut headers = vec![(METHOD, header(method))];
        headers.extend(version.into_iter().chain(name));
        Self::Pass(Passed {
            id,
            headers,
            kind: match method {
                "initialize" => Kind::First,
                "tools/call" => Kind::Call,
                _ => Kind::Other,
            },
        })
    }
}

/// The answer to a request that the server did not answer.
pub(super) fn no_answer(id: &str, why: &str) -> String {
    failure(id, NO_ANSWER, why)
}

fn failure(id: &str, code: i32, why: &str) -> String {
    let id: Value = serde_json::from_str(id).unwrap_or(Value::Null);
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": why } }).to_string()
}

/// What a request is about, for those methods that are about something.
fn name<'a>(method: &str, params: &'a Value) -> Option<&'a str> {
    let key = match method {
        "tools/call" | "prompts/get" => "name",
        "resources/read" | "resources/subscribe" | "resources/unsubscribe" => "uri",
        _ => return None,
    };
    params[key].as_str()
}

/// A value in a header, in base64 where it could not stand by itself. The form is the protocol's.
fn header(value: &str) -> String {
    let is_plain = value.bytes().all(|byte| matches!(byte, b' '..=b'~')) && value.trim() == value;
    let looks_encoded = value.starts_with("=?base64?") && value.ends_with("?=");
    if is_plain && !looks_encoded {
        return value.to_owned();
    }
    format!("=?base64?{}?=", BASE64_STANDARD.encode(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn passed(line: &str, agreed: Option<&str>) -> Passed {
        match Message::read(line.as_bytes(), agreed) {
            Message::Pass(passed) => passed,
            other @ (Message::Cancel(_) | Message::Nothing | Message::Wrong(_)) => {
                panic!("{other:?}")
            }
        }
    }

    #[test]
    fn the_headers_say_what_is_in_the_message() {
        let modern = r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"get_page",
            "_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}}"#;
        assert_eq!(
            passed(modern, Some("2025-06-18")),
            Passed {
                id: Some("7".to_owned()),
                headers: vec![
                    (METHOD, "tools/call".to_owned()),
                    (VERSION, "2026-07-28".to_owned()),
                    (NAME, "get_page".to_owned()),
                ],
                kind: Kind::Call,
            }
        );
        let older = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
        let older = passed(older, Some("2025-06-18"));
        assert_eq!((older.id, older.kind), (None, Kind::Other));
        assert_eq!(older.headers[1], (VERSION, "2025-06-18".to_owned()));
        let first = passed(
            r#"{"id":"a","method":"initialize","params":{"name":"x"}}"#,
            None,
        );
        assert_eq!(first.kind, Kind::First);
        assert_eq!(first.headers, [(METHOD, "initialize".to_owned())]);
    }

    #[test]
    fn a_name_that_no_header_can_hold_is_encoded() {
        for (name, want) in [
            ("us-west1", "us-west1"),
            ("two words", "two words"),
            ("Hello, 世界", "=?base64?SGVsbG8sIOS4lueVjA==?="),
            (" padded ", "=?base64?IHBhZGRlZCA=?="),
            ("line1\nline2", "=?base64?bGluZTEKbGluZTI=?="),
            ("=?base64?literal?=", "=?base64?PT9iYXNlNjQ/bGl0ZXJhbD89?="),
        ] {
            assert_eq!(header(name), want);
        }
        let read = r#"{"id":1,"method":"resources/read","params":{"uri":"zettel:page/é"}}"#;
        assert_eq!(
            passed(read, None).headers[1],
            (NAME, header("zettel:page/é"))
        );
    }

    #[test]
    fn what_is_no_request_is_not_passed_on() {
        let read = |line: &str| Message::read(line.as_bytes(), None);
        let cancel = r#"{"method":"notifications/cancelled","params":{"requestId":"a"}}"#;
        assert_eq!(read(cancel), Message::Cancel("\"a\"".to_owned()));
        assert_eq!(read(r#"{"id":1,"result":{}}"#), Message::Nothing);
        for (line, code) in [
            ("{", -32700),
            ("[]", -32600),
            ("{\"id\":1}", -32600),
            ("7", -32600),
        ] {
            let Message::Wrong(answer) = read(line) else {
                panic!("{line}");
            };
            let answer: Value = serde_json::from_str(&answer).unwrap();
            assert_eq!(answer["error"]["code"], code, "{line}");
        }
        assert!(matches!(
            Message::read(b"\"\xff\"", None),
            Message::Wrong(_)
        ));
    }
}
