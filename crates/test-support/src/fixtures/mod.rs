//! People and workspaces to test with. Written with SQL, so they are quick to make and do not
//! depend on the code under test.

mod bodies;
mod pages;
mod people;
mod provider;
mod world;

pub use bodies::{Bodies, BodyWorld, every_block, paragraph};
pub use pages::{PageWorld, TestSpace, Tree};
pub use people::{Actor, PASSWORD};
pub use provider::ISSUER;
pub use world::{Fixture, World};
