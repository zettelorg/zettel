//! People and workspaces to test with. Written with SQL, so they are quick to make and do not
//! depend on the code under test.

mod people;
mod world;

pub use people::{Actor, PASSWORD};
pub use world::{Fixture, World};
