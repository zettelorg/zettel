//! Tests against a real Postgres, one module per area. Each test has its own database, cloned from
//! the migrated template, and ends with `db.close().await`.

mod access;
mod approver;
mod assistant;
mod body;
mod cleanup;
mod comments;
mod connect;
mod doors;
mod errors;
mod files;
mod identity;
mod imports;
mod inbox;
mod once;
mod personal;
#[cfg(test)]
mod previews;
mod principal;
mod public;
mod removal;
mod search;
mod spelling;
mod sso;
mod stored;
mod support;
mod tags;
mod tenancy;
mod tree;
mod waiting;
