//! The HTTP server as a library, so integration tests and the `gen` binary can
//! build the exact router and OpenAPI document the `zettel` binary serves.

mod activity;
mod app_error;
mod audience;
pub mod auth;
pub mod collab;
mod compression;
mod config;
mod content;
mod cpu;
pub mod error;
mod events;
mod files;
mod http;
mod identity;
mod imports;
mod mcp;
mod memory;
mod meta;
mod openapi;
mod pages;
mod personal;
mod places;
mod redacted;
mod router;
mod search;
mod sharing;
mod spa;
mod spaces;
pub mod sso;
mod state;
mod stub;
mod tags;
mod tenancy;

pub use activity::keep_token_reads;
pub use collab::Collab;
pub use config::{Config, Mcp, PublicUrl, log_filter_from_env};
pub use cpu::{Cpu, CpuPanic, Lane};
pub use error::ApiError;
pub use files::Files;
pub use memory::Memory;
pub use openapi::{document, openapi_json};
pub use redacted::Redacted;
pub use router::router;
pub use search::Search;
pub use state::AppState;
