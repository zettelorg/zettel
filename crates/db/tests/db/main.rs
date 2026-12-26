//! Tests against a real Postgres, one module per area. Each test has its own database, cloned from
//! the migrated template, and ends with `db.close().await`.

mod access;
mod cleanup;
mod connect;
mod doors;
mod errors;
mod identity;
mod once;
mod personal;
mod principal;
mod sso;
mod stored;
mod support;
mod tenancy;
mod tree;
