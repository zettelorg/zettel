//! What can be wrong with a document. Every sentence says what the author of the route has to do.

use std::fmt;

/// Everything that is wrong with a document, not only the first thing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problems(pub(crate) Vec<Problem>);

impl Problems {
    pub fn iter(&self) -> impl Iterator<Item = &Problem> {
        self.0.iter()
    }
}

impl fmt::Display for Problems {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the OpenAPI document breaks the rules for routes:")?;
        for problem in &self.0 {
            write!(f, "\n  {problem}")?;
        }
        Ok(())
    }
}

impl std::error::Error for Problems {}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{about}: {broken}")]
pub struct Problem {
    /// `GET /api/health`, or the name of a schema.
    pub about: String,
    pub broken: Broken,
}

impl Problem {
    pub(crate) fn new(about: impl Into<String>, broken: Broken) -> Self {
        Self {
            about: about.into(),
            broken,
        }
    }
}

/// One broken rule. `place` is a status, a parameter, or `the body`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Broken {
    // What cannot be read.
    #[error("no program can send this method")]
    Method,
    #[error("needs exactly one tag, of small letters")]
    Tag,
    #[error("answers both {0} and {1}; a route has one successful answer")]
    TwoAnswers(String, String),
    #[error(
        "a 206 is a range of bytes, so there is a 200 with all of them, both application/octet-stream"
    )]
    Range,
    #[error("documents no success: a 2xx, the 101 of a WebSocket or a 3xx")]
    NoAnswer,
    #[error("{0}: is a reference; document it on the route itself")]
    Reference(String),
    #[error("a 204 has no body")]
    BodyIn204,
    #[error("the body is optional; take one always, or never")]
    OptionalBody,
    #[error(
        "{0}: needs one application/json or application/octet-stream body, or, for an answer, the status 204"
    )]
    Content(String),
    #[error("{0}: the schema has no name of its own; make it a type in crates/api")]
    Nameless(String),
    #[error("{place}: {location} is not a schema of the document")]
    UnknownSchema { place: String, location: String },
    #[error("{0} is not in the path or the query, so no client sends it")]
    ParameterPlace(String),
    #[error("{{{0}}} is not documented")]
    Undocumented(String),
    #[error("{0} is not in the path")]
    NotInPath(String),
    #[error("{0}: a list goes in the query, with commas: `style = Form, explode = false`")]
    ListStyle(String),
    #[error("cannot be written as JSON: {0}")]
    Json(String),

    // What a route declares.
    #[error("needs `x-audience`")]
    NoAudience,
    #[error("`x-token` goes with every audience but `public`, if only as `none`")]
    TokenAndAudience,
    #[error("`{key}` cannot be {value}")]
    Word { key: &'static str, value: String },
    #[error("`{0}` means nothing here; is it misspelt?")]
    Extension(String),
    #[error("needs an `x-effect`")]
    NoEffect,
    #[error("is a GET, which only reads, and must not have an `x-effect`")]
    EffectOfGet,

    // Names and texts.
    #[error("its name is not <verb>_<object> with a verb of the list")]
    Name,
    #[error("its summary is not one sentence of at most 200 characters")]
    Summary,
    #[error("{0}: a parameter in the query needs a description")]
    NoDescription(String),
    #[error("has the same name as {0}")]
    SameId(String),
    #[error("has the same command as {0}")]
    SameCommand(String),

    // What a route does.
    #[error("its body has the type {0}, so its effect is `share`")]
    Shares(String),
    #[error("changes who has access, so it answers with 204: the caller may have lost theirs")]
    AnswersAfterShare,
    #[error("`x-level: full` on a change needs `x-token: full`, `admin` or `none`")]
    FullLevel,
    #[error("API tokens may call it, and its answer has the secret {0}")]
    Secret(String),
    #[error("`x-mcp: core` is for a route that is a tool and neither shares nor destroys")]
    Core,
    #[error("{0} routes are `x-mcp: core`; at most {max} may be", max = crate::rules::MAX_CORE)]
    TooManyCore(usize),
}
