//! Everything the end-to-end tests in `tests/journeys/` need: the real programs, started as an operator
//! or a person starts them, clients that talk to them from outside, and a network that fails on demand.
//!
//! A test begins with a [`Stage`]: a database of its own and a server on it. Whatever a test starts
//! ends with it, also when it panics. A server that a test did not stop shows its log.

#![cfg(unix)]

mod assistant;
mod member;
mod output;
mod person;
mod port;
mod programs;
mod provider;
mod server;
pub mod shipped;
mod site;
mod stage;
mod tap;
mod wire;
mod words;

pub use assistant::{Assistant, Speaks, Told};
pub use member::Member;
pub use person::{Call, CallError, Person, refused};
pub use port::free_address;
pub use programs::{program, shell};
pub use provider::{Provider, ProviderIdentity};
pub use server::{Server, Settings};
pub use site::Site;
pub use stage::{Rounds, Stage, rounds};
pub use tap::{Asked, Came, Connection, Moment, Tap};
pub use wire::{Commit, Fault, Wire};
pub use words::{password, secret_in, typed};
pub use zettel_test_support::{until, until_found};
