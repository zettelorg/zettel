//! What a tool answers when it did not do what it was asked for. The model reads it, and can act on it.

use serde_json::{Map, Value, json};
use zettel_api::{ApiErrorBody, ApiErrorCode};
use zettel_ops::UnknownName;

use crate::input::Late;
use crate::reply::Reply;

/// The body of a failed call: that of a failed request to the API, perhaps with more fields.
#[derive(Debug, Clone, PartialEq)]
pub struct Failure(Map<String, Value>);

/// What can only go wrong here, and has no code in the API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolProblem {
    /// What was cut is not the same any more.
    ChangedMeanwhile,
    /// No call can do this with this token.
    NotWithThisToken,
}

/// What a failed request for a change says about the change.
#[derive(Debug)]
pub(crate) enum Said {
    /// A request before this one has made it, whoever sent that. So it is done, and this is the answer.
    DoneBefore(Reply),
    /// The server does not know whether it has made it.
    OutcomeUnknown,
    /// The server could not make it at this moment. The same request can still come to something.
    NotNow,
    /// This request did not make it, and neither would the next one.
    Refused,
}

impl ToolProblem {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ChangedMeanwhile => "changed_meanwhile",
            Self::NotWithThisToken => "not_with_this_token",
        }
    }
}

impl Failure {
    pub fn new(problem: ToolProblem, message: impl Into<String>) -> Self {
        Self::with_code(problem.as_str(), message.into(), None)
    }

    /// The arguments are wrong, and `field` is the one to change.
    pub fn bad_request(message: impl Into<String>, field: &str) -> Self {
        Self::with_code(
            ApiErrorCode::BadRequest.as_str(),
            message.into(),
            Some(field),
        )
    }

    /// As the API says it. The cause is in the log.
    #[must_use]
    pub fn internal() -> Self {
        let message = "internal server error".to_owned();
        Self::with_code(ApiErrorCode::Internal.as_str(), message, None)
    }

    /// For a change that was given up while it may have been made.
    pub(crate) fn out_of_time(late: Late) -> Self {
        let message = match late {
            Late::MayBeMade | Late::WaitsForFiles => {
                "this took too long, and may be saved or not: look before you try again"
            }
            Late::GoesOn => "it is still coming: call again with the same arguments to wait for it",
        };
        let code = ApiErrorCode::OutcomeUnknown;
        Self::with_code(code.as_str(), message.to_owned(), None)
    }

    /// What the answer to a request for a change says about that change.
    pub(crate) fn about_the_change(&self) -> Said {
        let is = |code: ApiErrorCode| self.code() == code.as_str();
        if is(ApiErrorCode::AlreadyDone) {
            Said::DoneBefore(self.done_before())
        } else if is(ApiErrorCode::OutcomeUnknown) {
            Said::OutcomeUnknown
        } else if is(ApiErrorCode::Unavailable) {
            Said::NotNow
        } else {
            Said::Refused
        }
    }

    /// The answer to a change that a request before this one has made. What the first request was answered is gone, so
    /// this says what was made, if the server can say it.
    fn done_before(&self) -> Reply {
        let mut done = Reply::done();
        if let Some(made) = self.0.get("made").filter(|made| !made.is_null()) {
            done.insert("made", made.clone());
        }
        let note = "an earlier try of this call did it, and what that was answered got lost";
        done.insert("note", note);
        done
    }

    /// What the API answered to a request, if it is an error of the API.
    pub(crate) fn from_api(body: Value) -> Option<Self> {
        let known: Result<ApiErrorBody, _> = serde_json::from_value(body.clone());
        match (known, body) {
            (Ok(_), Value::Object(body)) => Some(Self(body)),
            (Ok(_) | Err(_), _) => None,
        }
    }

    fn with_code(code: &str, message: String, field: Option<&str>) -> Self {
        let mut body = Map::new();
        body.insert("code".to_owned(), code.into());
        body.insert("message".to_owned(), message.into());
        body.insert("field".to_owned(), json!(field));
        Self(body)
    }

    /// Says one more thing.
    pub(crate) fn and(mut self, name: &str, value: impl Into<Value>) -> Self {
        self.0.insert(name.to_owned(), value.into());
        self
    }

    #[must_use]
    pub fn code(&self) -> &str {
        let code = self.0.get("code").and_then(Value::as_str);
        code.unwrap_or_default()
    }

    /// The argument that has to change, if it is about one.
    #[must_use]
    pub fn field(&self) -> Option<&str> {
        self.0.get("field").and_then(Value::as_str)
    }

    #[cfg(test)]
    pub(crate) fn into_body(self) -> Value {
        Value::Object(self.0)
    }
}

/// The server says the same of a request.
impl From<UnknownName> for Failure {
    fn from(unknown: UnknownName) -> Self {
        Self::bad_request(unknown.to_string(), unknown.field())
    }
}

impl From<Failure> for Reply {
    fn from(failure: Failure) -> Self {
        failure.0.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_error_of_the_api_is_passed_on() {
        let error = json!({ "code": "conflict", "message": "a name", "field": "name" });
        let failure = Failure::from_api(error.clone()).unwrap();
        assert_eq!(failure.into_body(), error);
        for other in [
            json!("<html>"),
            json!({}),
            json!({ "code": "teapot", "message": "", "field": null }),
        ] {
            assert_eq!(Failure::from_api(other), None);
        }
    }
}
