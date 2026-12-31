//! What to make of the answer to a call when it was sent before, and one of those tries may have done it.
//!
//! The model does not know of them. If it hears of a failure it calls the tool again, which is another change.

use serde_json::{Value, json};
use zettel_api::ApiErrorCode;

use crate::done_before;
use crate::exit::Exit;
use crate::report::LOOK_FIRST;

/// What the failure of a tool says about the other tries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Says {
    /// One of them did it.
    Done,
    /// None of them did: the server looks for that before it refuses a change.
    NotDone,
    Nothing,
}

impl Says {
    fn of(code: &str) -> Self {
        match ApiErrorCode::try_from(code) {
            Ok(ApiErrorCode::AlreadyDone) => Self::Done,
            // The tools say it by themselves as well, about arguments that they do not take, and the server can have
            // been replaced since by one that takes others.
            Ok(ApiErrorCode::BadRequest) => Self::Nothing,
            Ok(code) if Exit::of_code(code).is_settled() => Self::NotDone,
            // The tools have words of their own, for what they refuse without asking the API.
            Ok(_) | Err(_) => Self::Nothing,
        }
    }
}

/// An answer as the client is to hear it: in other words if as it is it would say something wrong or too little.
pub(super) fn told(answer: String) -> String {
    let message = serde_json::from_str(&answer).ok();
    message.and_then(in_other_words).unwrap_or(answer)
}

fn in_other_words(mut message: Value) -> Option<String> {
    if let Some(error) = message.get_mut("error") {
        // The protocol refuses a message without a look at what was done.
        look_first(error);
        return Some(message.to_string());
    }
    let result = message.get_mut("result")?;
    if result["isError"] != true {
        return None;
    }
    let mut failure = result["structuredContent"].take();
    let is_error = match Says::of(failure["code"].as_str().unwrap_or_default()) {
        Says::NotDone => return None,
        Says::Done => {
            failure = done_before::done(&failure);
            false
        }
        Says::Nothing => {
            look_first(&mut failure);
            true
        }
    };
    result["content"] = json!([{ "type": "text", "text": failure.to_string() }]);
    result["structuredContent"] = failure;
    result["isError"] = is_error.into();
    Some(message.to_string())
}

/// Adds that to the `message` of a failure.
fn look_first(failure: &mut Value) {
    if !failure.is_object() {
        *failure = json!({});
    }
    let said = failure["message"].as_str().unwrap_or("it failed");
    failure["message"] = format!("{said}. {LOOK_FIRST}").into();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed(code: &str) -> Value {
        let failure = json!({ "code": code, "message": "no", "field": null,
                              "made": { "kind": "page", "page_id": "7" } });
        json!({ "jsonrpc": "2.0", "id": 1, "result": {
            "isError": true, "structuredContent": failure,
            "content": [{ "type": "text", "text": failure.to_string() }],
        } })
    }

    fn read(message: Value) -> Value {
        serde_json::from_str(&told(message.to_string())).unwrap()
    }

    #[test]
    fn what_another_try_has_done_is_a_success() {
        let result = read(failed("already_done"))["result"].take();
        assert_eq!(result["isError"], false);
        let done = json!({ "done": true, "made": { "kind": "page", "page_id": "7" } });
        assert_eq!(result["structuredContent"], done);
        let text: Value =
            serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(text, done);
    }

    #[test]
    fn a_failure_that_says_nothing_about_the_others_is_not_the_last_word() {
        for code in [
            "unavailable",
            "outcome_unknown",
            "internal",
            "rate_limited",
            "bad_request",
            "a_word_of_its_own",
        ] {
            let result = read(failed(code))["result"].take();
            assert_eq!(result["isError"], true, "{code}");
            let failure = &result["structuredContent"];
            assert_eq!(failure["code"], code);
            let said = format!("no. {LOOK_FIRST}");
            assert_eq!(failure["message"], said.as_str(), "{code}");
            assert!(
                result["content"][0]["text"]
                    .as_str()
                    .unwrap()
                    .contains(&said)
            );
        }
        let refused = json!({ "jsonrpc": "2.0", "id": 1, "error": { "code": -32603, "message": "cancelled" } });
        let refused = read(refused);
        assert_eq!(refused["error"]["code"], -32603);
        assert!(
            refused["error"]["message"]
                .as_str()
                .unwrap()
                .contains(LOOK_FIRST)
        );
    }

    #[test]
    fn whatever_says_enough_goes_on_as_it_is() {
        for code in ["conflict", "not_found"] {
            assert_eq!(read(failed(code)), failed(code), "{code}");
        }
        let done = json!({ "id": 1, "result": { "structuredContent": {} } });
        assert_eq!(read(done.clone()), done);
    }
}
