//! The HTTP server as a library, so integration tests and the `gen` binary can
//! build the exact router and OpenAPI document the `zettel` binary serves.

mod app_error;
mod audience;
pub mod auth;
mod collab;
mod compression;
mod config;
mod content;
pub mod error;
mod events;
mod files;
mod http;
mod identity;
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
mod stub;
mod tenancy;

pub use config::{Config, PublicUrl, log_filter_from_env};
pub use error::ApiError;
pub use openapi::{document, openapi_json};
pub use redacted::Redacted;
pub use router::router;
pub use state::AppState;
pub use stub::NotBuilt;
