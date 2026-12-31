//! One route, with everything a program has to know to call it.

use std::collections::BTreeSet;
use std::fmt;

use crate::effect::{Audience, Effect, Exposure, Level, TokenNeed, words};
use crate::names::{Group, OperationId};
use crate::schema::SchemaRef;

/// The extension of a route whose handler is not written: the one place that knows it.
pub const NOT_BUILT: &str = "x-not-built";

/// What the description of such a route begins with, for a person who reads the document and sees no extension.
/// The server writes it from the mark, so it is there with the mark and gone with it.
pub const NOT_BUILT_YET: &str = "Not built yet: whoever it lets in is answered `internal` (500).";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Operation {
    /// Also the name of the MCP tool.
    pub id: OperationId,
    pub method: Method,
    pub path: PathTemplate,
    /// The first word of the command.
    pub group: Group,
    /// The rest of the command: `add-member`.
    pub verb: String,
    /// One sentence on one line.
    pub summary: String,
    /// Conditions and error codes, in paragraphs. May be empty.
    pub details: String,
    pub audience: Audience,
    pub token: TokenNeed,
    /// What the caller must be able to do with the page or space, if it is about one.
    pub level: Option<Level>,
    pub effect: Effect,
    /// Whether a token for one space may call it.
    pub in_space: bool,
    /// Whether its handler is written. One that is not says so where it is declared ([`NOT_BUILT`]), answers
    /// `internal` to whoever gets through, and is offered to nobody: it is no tool and no command.
    pub is_built: bool,
    /// Whether it is only there still for programs that know it (`deprecated`). It works as ever. No tool is made of it,
    /// and its command says so. What takes its place is for its description to say.
    pub is_deprecated: bool,
    pub tool: Exposure,
    /// Those of the path in its order, then those of the query. None for [`Answer::Redirect`]: another
    /// server sends a browser there, with whatever that server chose.
    pub parameters: Vec<Parameter>,
    pub body: Body,
    /// Of the successful answer: 201, for example.
    pub status: u16,
    pub answer: Answer,
    /// The statuses of everything that can go wrong, all with the body of an API error.
    pub refusals: BTreeSet<u16>,
}

words! {
    pub Method {
        Get = "GET",
        Put = "PUT",
        Post = "POST",
        Patch = "PATCH",
        Delete = "DELETE",
    }
}

impl Method {
    /// `None` for a method that no route has.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::read(name)
    }
}

/// `/api/workspaces/{workspace_id}`, which is also what axum calls the matched path.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct PathTemplate(String);

impl PathTemplate {
    pub(crate) fn new(path: &str) -> Self {
        Self(path.to_owned())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The names in the braces, in their order.
    pub fn placeholders(&self) -> impl Iterator<Item = &str> {
        self.0
            .split('{')
            .skip(1)
            .filter_map(|rest| Some(rest.split_once('}')?.0))
    }
}

impl fmt::Display for PathTemplate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parameter {
    pub name: String,
    pub place: Place,
    pub required: bool,
    /// Never empty for one in the query.
    pub description: String,
    /// Whether it is only still taken from older programs. No tool has it, and a command says so.
    pub is_deprecated: bool,
    /// A list is written as `a,b,c`.
    pub value: Named,
    /// The largest number that this route takes, if its type has larger ones.
    pub most: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Path,
    Query,
}

/// A type with a name in `crates/api`, or a list of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Named {
    One(SchemaRef),
    List(SchemaRef),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    None,
    Json(SchemaRef),
    Bytes,
}

/// The one successful answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// A 204.
    Nothing,
    Json(Shape),
    Bytes(Bytes),
    /// `text/event-stream`: one event after the other, each of this type as JSON, until the last one.
    Events(SchemaRef),
    /// A 101: the route opens a WebSocket.
    Socket,
    /// Nothing but a 3xx: for browsers only.
    Redirect,
}

/// The bytes of an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bytes {
    pub media: Media,
    pub extent: Extent,
}

words! {
    /// What the document says that bytes are.
    pub Media {
        /// A file as somebody stored it. The answer itself names the type that the file has. A body that is
        /// sent is of this kind and of no other: it is what lifts the limits on the time and the size of an
        /// upload.
        File = "application/octet-stream",
        /// An archive that is made while it is sent, and the answer says so too.
        Zip = "application/zip",
        /// A table as text, made while it is sent: one line for each row.
        Csv = "text/csv",
    }
}

/// How much of the bytes one answer has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extent {
    Whole,
    /// A request with a `Range` header may get that range and a 206, and any other gets all with a 200.
    /// The 206 says so; the header is no parameter.
    WholeOrRange,
}

/// The names that every list has: what is in it, and where it goes on.
pub const ITEMS: &str = "items";
pub const NEXT: &str = "next";

/// And those with which the next part of a list is asked for, and how much of it.
pub const AFTER: &str = "after";
pub const LIMIT: &str = "limit";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shape {
    One(SchemaRef),
    /// `whole` has a list as [`ITEMS`] and says as [`NEXT`] where it goes on, with what else there may be beside them.
    List {
        whole: SchemaRef,
        parts: Parts,
    },
}

/// Whether a list comes in parts, and how the next one is asked for: by sending the value of [`NEXT`] as [`AFTER`], until
/// it is null. [`LIMIT`] says how many items a part has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Parts {
    /// It is always there as a whole, and [`NEXT`] is always null.
    Whole,
    /// With both in the query.
    ByQuery,
    /// With both in the body, beside whatever else asks for the list, as in a search. No program reads such a list to its
    /// end by itself.
    ByBody,
}

impl Shape {
    /// The type of the whole answer.
    #[must_use]
    pub fn schema(&self) -> &SchemaRef {
        match self {
            Self::One(schema) | Self::List { whole: schema, .. } => schema,
        }
    }
}
