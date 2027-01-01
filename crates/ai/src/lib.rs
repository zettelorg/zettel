//! Talks to providers of language models. It knows nothing of pages, people or the database.
//!
//! What a provider gets is what [`Endpoint`] is asked to send, and nothing beside it: no word about the machine,
//! nothing from the environment. It goes to the one address that an admin of the server has entered, never on to
//! another one, and never twice. See `network.rs` for which addresses that can be, and `claude.rs` for what the
//! SDK would tell by itself.
//!
//! A connection is [checked](check), and a question is asked over it with [`Endpoint::chat`]. [`Endpoint::vectors`] asks another
//! kind of model what texts mean.

mod address;
mod answer;
mod broken;
pub mod chat;
pub mod check;
mod claude;
mod compatible;
mod endpoint;
mod events;
mod fewer;
mod key;
mod network;
pub mod took;
#[cfg(test)]
mod vectors_tests;

pub use address::{Address, BadAddress};
pub use broken::{Broken, Trouble};
pub use endpoint::{Endpoint, FoundModel, Protocol};
pub use key::ProviderKey;
/// On which side of the network of the server a provider is: `zettel-reach` says it, and has the one type for it.
pub use zettel_reach::Side;
