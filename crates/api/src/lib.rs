//! Wire types for the HTTP API.
//!
//! Every type here derives three things, and each derive is one of the three
//! places the type shows up:
//!
//! - `serde` — the JSON the server actually sends;
//! - `utoipa::ToSchema` — its schema in `api/openapi.json`;
//! - `ts_rs::TS` — its TypeScript twin in `web/src/api/generated/`.
//!
//! Because all three come from one definition they cannot drift apart, and
//! `cargo run -p zettel-server --bin gen -- --check` fails CI if the committed
//! generated files are stale.
//!
//! # The rule for wire types
//!
//! Every type that crosses the HTTP boundary (request bodies, response bodies,
//! error bodies, and every type they contain) lives in this crate, derives
//! `Serialize`/`Deserialize` + `ToSchema` + `TS`, and is reachable from
//! [`export_typescript`]. The web UI imports these generated types (through
//! `web/src/api/types.ts`) and never declares its own shape for API JSON.
//!
//! This is enforced, not merely conventional: `crates/server/tests/wire_types.rs`
//! fails when the schemas in the OpenAPI document and the files
//! [`export_typescript`] writes differ in either direction. A DTO a route uses
//! but that is missing here fails `mise run test:rust`, and so does a type
//! exported here that the OpenAPI document never mentions (register it under
//! `components(schemas(..))` in `ApiDoc` if no route references it yet).
//!
//! # ts-rs conventions
//!
//! - Doc comments become JSDoc in the generated TypeScript, so document the
//!   type here, once.
//! - `serde` renames are honoured (the `serde-compat` feature), so the TS
//!   field and variant names are the JSON ones.
//! - `Option<T>` is emitted as `T | null`, matching serde's default of writing
//!   `null`. If a field is instead omitted when absent
//!   (`#[serde(default, skip_serializing_if = "Option::is_none")]`), ts-rs
//!   emits `field?: T` on its own; `#[ts(optional)]` is only for the rare
//!   field that is omitted by some other means.
//! - 64/128-bit integers become `bigint`, which `JSON.parse` never produces.
//!   Do not put `i64`/`u64` on the wire: use `i32`/`u32` (or `f64`) when the
//!   value fits in a JS number, or a string newtype (an id, a decimal) when it
//!   does not.
//!
//! # Ids and names
//!
//! Declare them with the macros in `newtypes.rs`, one line each: `wire_id!` for an id, which
//! becomes a branded string in TypeScript, and `wire_name!` for short text that is trimmed,
//! bounded, visible and free of control characters.

mod items;
mod newtypes;

use std::path::Path;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

pub use items::{Item, ItemId, ItemName, NewItem};
pub use newtypes::{NameError, WireId};

/// Liveness of the server, plus the state of its dependencies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Health {
    pub status: HealthStatus,
}

/// What a responding server reports about itself. A server that answers at
/// all is alive; the variant says whether its dependencies are too.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "lowercase")]
pub enum HealthStatus {
    /// The server and every dependency (the database) are reachable.
    Ok,
    /// The server is up but a dependency (the database) is not answering.
    Degraded,
}

/// Build metadata for the running server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Info {
    pub name: String,
    pub version: String,
}

/// The JSON body of every non-2xx API response.
///
/// Clients branch on `code`; `message` is for humans and logs and may change
/// without notice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ApiErrorBody {
    pub code: ApiErrorCode,
    pub message: String,
}

/// Machine-readable reason for a failed request. Each code maps to exactly one
/// HTTP status. Add variants as new failure modes appear; the UI handles every
/// code exhaustively, so a new variant breaks `tsc` until it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum ApiErrorCode {
    /// 400: the request was malformed or failed validation.
    BadRequest,
    /// 404: no such route or resource.
    NotFound,
    /// 500: the server failed; the details are in the server log, not here.
    Internal,
    /// 503: a dependency (the database) is unreachable; retrying later can
    /// succeed.
    Unavailable,
}

/// Writes one `.ts` file per API type into `dir`.
///
/// This is an explicit function rather than `#[ts(export)]`, which would emit
/// the bindings as a side effect of `cargo test`. List every root type here;
/// `export_all` also writes the types each one references. The
/// `crates/server/tests/wire_types.rs` test fails if this list and the OpenAPI
/// document disagree.
///
/// # Errors
///
/// Returns [`ts_rs::ExportError`] if a file cannot be written.
pub fn export_typescript(dir: &Path) -> Result<(), ts_rs::ExportError> {
    // `bigint` is ts-rs's default too; it is spelled out because it is a wire
    // decision (see the module docs), not an accident of the default.
    let config = ts_rs::Config::new()
        .with_out_dir(dir)
        .with_large_int("bigint");
    Health::export_all(&config)?;
    Info::export_all(&config)?;
    ApiErrorBody::export_all(&config)?;
    Item::export_all(&config)?;
    NewItem::export_all(&config)?;
    Ok(())
}
