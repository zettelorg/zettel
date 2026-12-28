//! What the assistant may use and read: the connections of the server, what a workspace chose of them, who has
//! agreed, and which spaces are open.
//!
//! The keys of connections are here as the server has sealed them. Nothing here can open one.

mod connections;
mod spaces;
mod workspace;

pub use connections::{NewKey, StoredConnection, WantedConnection};
pub(crate) use spaces::{is_open, withdraw_all};
pub use workspace::{AssistantInUse, OfferedConnection};
