//! What the assistant may use and read: the connections of the server, what a workspace chose of them, who has
//! agreed, and which spaces are open. And what people have asked it: their conversations, how a question is
//! answered, and how much of a day that has used.
//!
//! The keys of connections are here as the server has sealed them. Nothing here can open one.

mod asking;
mod connections;
mod conversations;
mod end;
mod helping;
mod reach;
mod rests;
mod sealed;
mod spaces;
mod stored;
mod told;
mod turns;
mod usage;
mod workspace;

pub use asking::{Destination, GoOn, MaySend, Over};
pub(crate) use connections::connection_of;
pub use connections::{NewKey, StoredConnection, WantedConnection};
pub use conversations::{MOST_CONVERSATIONS, StoredConversation};
pub use end::TurnEnd;
pub use helping::Helping;
pub use rests::Earlier;
pub use sealed::{KeyOfConnection, SealedKey};
pub(crate) use spaces::{is_open, withdraw_all};
pub use stored::{AnswerText, Lookup, StoredTurn};
pub use turns::{AskedTurn, Begins, Ended, LONGEST_TURN, NotBegun, RunningTurn};
pub use usage::{FOR_THE_ANSWER, Limit, Tokens};
pub(crate) use workspace::assistant_may_ask;
pub use workspace::{AssistantFor, AssistantInUse, OfferedConnection};
