//! What can be wrong with a document. Every sentence says what the author of the route has to do.

use std::fmt;

use crate::rules::PROVIDERS_ROUTE;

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
    #[error(
        "a text/event-stream says with `item_schema` which type its events have, and has no `body`"
    )]
    Events,
    #[error("a 204 has no body")]
    BodyIn204,
    #[error("the body is optional; take one always, or never")]
    OptionalBody,
    #[error(
        "{0}: needs one application/json or application/octet-stream body, or, for an answer, an application/zip, a text/csv, a text/event-stream or the status 204"
    )]
    Content(String),
    #[error("{0}: the schema has no name of its own; make it a type in crates/api")]
    Nameless(String),
    #[error("{place}: {location} is not a schema of the document")]
    UnknownSchema { place: String, location: String },
    #[error("has an object inside another; make it a type in crates/api")]
    InlineObject,
    #[error("has an id without a type of its own; declare it with `wire_id!`")]
    InlineId,
    #[error("the format {0:?} is not in `FORMATS` in crates/ops/src/schema/mod.rs")]
    Format(String),
    #[error("{name} is of another type than `{wanted}`")]
    IdType { name: String, wanted: String },
    #[error("{0} is there twice")]
    Twice(String),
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
    #[error("only `{PROVIDERS_ROUTE}` is for the server of a sign-in provider")]
    Provider,
    #[error("`{0}` means nothing here; is it misspelt?")]
    Extension(String),
    #[error("is called `list_…`, so it answers with a list: `wire_list!` in crates/api")]
    NoList,
    #[error("needs an `x-effect`")]
    NoEffect,
    #[error("only a POST may have the `x-effect` `read`: every other method changes something")]
    ReadsByPost,
    #[error("deletes, so its `x-effect` is `destroy`")]
    Deletes,
    #[error("is a GET, which only reads, and must not have an `x-effect`")]
    EffectOfGet,

    // Names and texts.
    #[error("its name is not <verb>_<object> with a verb of the list")]
    Name,
    #[error("its summary is not one sentence of at most 200 characters")]
    Summary,
    #[error("{0} is deprecated, so no new program sends it: it cannot be required")]
    NeedsDeprecated(String),
    #[error("{0}: a parameter in the query needs a description")]
    NoDescription(String),
    #[error("has the same name as {0}")]
    SameId(String),
    #[error("has the same command as {0}")]
    SameCommand(String),

    // What a route does.
    #[error("it takes the type {0}, so its effect is `share`")]
    Shares(String),
    #[error(
        "changes who has access, so it answers with `AccessChanged`, `LevelSet` or a 204: the caller may have lost theirs"
    )]
    AnswersAfterShare,
    #[error(
        "changes something and leaves it there, so it answers with what there is now, and not with a 204"
    )]
    AnswersNothing,
    #[error("`x-level: full` on a change needs `x-token: full`, `admin` or `none`")]
    FullLevel,
    #[error("changes something, so `x-token` is `write` or more, or `none`")]
    WriteToken,
    #[error("`x-in-space` is for a route that takes API tokens and neither shares nor destroys")]
    InSpace,
    #[error(
        "answers with a bare list, which can never say that it goes on: declare the answer with `wire_list!` in crates/api"
    )]
    BareList,
    #[error(
        "answers with a list, so its answer has the list as `items` and a `next`: declare it with `wire_list!` in crates/api"
    )]
    List,
    #[error(
        "its list comes in parts, so it takes `after`, of the type of `next`, and `limit`: `PartOf<…>` among its `params`. For a search, both are in the body"
    )]
    Next,
    #[error("its list is always whole, so it takes no `after` and no `limit`")]
    WholeList,
    #[error(
        "the next part of a list is asked for with `after`, also where the newest comes first, and never with `before`"
    )]
    Before,
    #[error("API tokens may call it, and its answer has the secret {0}")]
    Secret(String),
    #[error(
        "is a GET, and its answer has the secret {0}: a link on another site leads to a GET, so a POST answers with a secret"
    )]
    SecretOfGet(String),
    #[error("`x-mcp: core` is for a route that is a tool and neither shares nor destroys")]
    Core,
    #[error("`x-mcp: off` is for a route that would be a tool otherwise")]
    Off,
    #[error("{0} routes are `x-mcp: core`; at most {max} may be", max = crate::rules::MAX_CORE)]
    TooManyCore(usize),
}
