//! One strict reading of the `OpenAPI` document. The UI's table of routes, the command line and the MCP
//! server are all made from it, so none of them can miss a route or describe it in its own way.
//!
//! [`Catalog::read`] either describes every route completely or says what is wrong with which one.
//! Nothing is guessed, and nothing is left out in silence.

mod catalog;
mod effect;
mod names;
mod not_yet;
mod operation;
mod problem;
mod read;
mod rules;
mod schema;
#[cfg(test)]
mod testing;

pub use catalog::{Catalog, outdated};
pub use effect::{Audience, Effect, Exposure, Reason, TokenNeed};
pub use names::{Group, OperationId};
pub use operation::{
    Answer, Body, Extent, Method, Named, Operation, Parameter, PathTemplate, Place, Shape,
};
pub use problem::{Broken, Problem, Problems};
pub use schema::{Asked, Field, Kind, Need, SchemaRef, Schemas, Written};
