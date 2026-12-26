//! The HTTP server as a library, so integration tests and the `gen` binary can
//! build the exact router and OpenAPI document the `zettel` binary serves.

mod activity;
mod app_error;
mod audience;
pub mod auth;
mod compression;
mod config;
pub mod error;
mod events;
mod http;
mod identity;
mod mcp;
mod meta;
mod openapi;
mod pages;
mod personal;
mod redacted;
mod router;
mod sharing;
mod spa;
mod spaces;
pub mod sso;
mod state;
mod tenancy;

pub use activity::keep_token_reads;
pub use config::{Config, Mcp, PublicUrl, log_filter_from_env};
pub use error::ApiError;
pub use openapi::{document, openapi_json};
pub use redacted::Redacted;
pub use router::router;
pub use state::AppState;
