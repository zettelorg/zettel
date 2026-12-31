//! In-process tests against the real router, one module per area. Each test has its own Postgres
//! database, cloned from the migrated template (`zettel_test_support::TestDb`), and ends with
//! `db.close().await`, which drops it.

mod assistant;
mod comments;
mod content;
mod databases;
mod described;
mod errors;
mod exports;
mod files;
mod http_rules;
mod identity;
mod imports;
mod inbox;
mod leaks;
mod mcp;
mod me;
mod meta;
mod openapi;
mod operations;
mod outages;
mod pages;
mod personal;
mod policies;
#[cfg(test)]
mod previews;
mod properties;
mod public;
mod refusals;
mod rows;
mod sandbox;
mod sealing;
mod search;
mod session;
mod sharing;
mod spaces;
mod sso;
mod support;
mod sweep;
mod tags;
mod tenancy;
