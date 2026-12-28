//! What people are told in a workspace: that a comment mentions them, answers them, or is on a page of theirs.
//!
//! A notification is a row of ids. [`recipients`] alone says who is told of a comment, and only somebody who
//! can read its page at that moment, in the transaction that writes it. [`notify`] alone makes a row. Whoever
//! reads the inbox, or counts it, begins with `inbox_cte!`, which asks the rule for reading once more: a row
//! about a page that its person cannot open any more stays where it is, is neither shown nor counted, and is
//! there again if they are let in again. It goes with its comment, with its page, with its person, and when it
//! is old ([`Db::thin_inboxes`](crate::Db::thin_inboxes)).

mod forget;
mod mark;
mod notify;
mod read;
mod recipients;
mod thin;

pub(crate) use forget::{Gone, forget};
pub(crate) use notify::notify;
pub(crate) use recipients::{Wrote, recipients};
pub use thin::{KEPT, KEPT_FOR};
