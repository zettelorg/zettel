//! People and workspaces to test with. Written with SQL, so they are quick to make and do not
//! depend on the code under test.

mod assistant;
mod bodies;
mod comments;
mod databases;
mod imports;
mod many;
mod pages;
mod people;
mod provider;
mod public;
mod tags;
mod world;

pub use assistant::AssistantWorld;
pub use bodies::{Bodies, BodyWorld, every_block, paragraph};
pub use comments::{CommentWorld, Comments, words};
pub use databases::{DatabaseWorld, Databases, Stored};
pub use imports::{ImportWorld, Imports};
pub use pages::{PageWorld, TestSpace, Tree};
pub use people::{Actor, PASSWORD};
pub use provider::ISSUER;
pub use public::{PublicLinks, PublicWorld, Published};
pub use tags::{TagWorld, Tags};
pub use world::{Fixture, World};
