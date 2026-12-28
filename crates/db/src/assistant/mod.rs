//! What the assistant may use and read: the connections of the server, what a workspace chose of them, who has
//! agreed, and which spaces are open.
//!
//! The keys of connections are here as the server has sealed them. Nothing here can open one.

mod connections;
mod reach;
mod sealed;
mod spaces;
mod told;
mod workspace;

pub use connections::{NewKey, StoredConnection, WantedConnection};
pub use sealed::{KeyOfConnection, SealedKey};
pub(crate) use spaces::{is_open, withdraw_all};
pub(crate) use workspace::assistant_may_ask;
pub use workspace::{AssistantFor, AssistantInUse, OfferedConnection};
