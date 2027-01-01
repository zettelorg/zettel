//! Tests against a real Postgres, one module per area. Each test has its own database, cloned from
//! the migrated template, and ends with `db.close().await`.

mod access;
mod arrival;
mod assistant;
mod body;
mod cleanup;
mod comments;
mod connect;
#[cfg(test)]
mod databases;
mod doors;
mod errors;
mod files;
mod folding;
mod identity;
mod imports;
mod inbox;
#[cfg(test)]
mod meaning;
mod once;
mod personal;
mod plans;
#[cfg(test)]
mod previews;
mod principal;
#[cfg(test)]
mod properties;
mod public;
mod removal;
#[cfg(test)]
mod rows;
mod search;
mod secret_keys;
mod spelling;
mod sso;
mod stored;
mod support;
mod tags;
mod tenancy;
mod tree;
mod waiting;
