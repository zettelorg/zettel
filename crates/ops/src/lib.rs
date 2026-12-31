//! One strict reading of the `OpenAPI` document. The UI's table of routes, the command line and the MCP
//! server are all made from it, so none of them can miss a route or describe it in its own way.
//!
//! [`Catalog::read`] either describes every route completely or says what is wrong with which one.
//! Nothing is guessed, and nothing is left out in silence.

mod catalog;
mod effect;
mod known;
mod names;
mod operation;
mod problem;
mod read;
mod rules;
mod schema;
#[cfg(test)]
mod testing;

pub use catalog::Catalog;
pub use effect::{Audience, Effect, Exposure, Level, Reason, TokenNeed};
pub use known::{UnknownName, unknown_name};
pub use names::{Group, OperationId};
pub use operation::{
    AFTER, Answer, Body, Bytes, Extent, ITEMS, LIMIT, Media, Method, NEXT, NOT_BUILT,
    NOT_BUILT_YET, Named, Operation, Parameter, Parts, PathTemplate, Place, Shape,
};
pub use problem::{Broken, Problem, Problems};
pub use schema::{Asked, Field, Fields, Kind, Need, SchemaRef, Schemas, Written};
