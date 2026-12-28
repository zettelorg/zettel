//! Talks to providers of language models. It knows nothing of pages, people or the database.
//!
//! What a provider gets is what [`Endpoint`] is asked to send, and nothing beside it: no word about the machine,
//! nothing from the environment. It goes to the one address that an admin of the server has entered, never on to
//! another one, and never twice. See `network.rs` for which addresses that can be, and `claude.rs` for what the
//! SDK would tell by itself.
//!
//! So far a connection can only be [checked](check).

mod address;
mod answer;
mod broken;
pub mod check;
mod claude;
mod compatible;
mod endpoint;
mod events;
mod key;
mod network;

pub use address::{Address, BadAddress, Place};
pub use broken::{Broken, Trouble};
pub use endpoint::{Endpoint, FoundModel, Protocol};
pub use key::ProviderKey;
