//! What people are told in a workspace: that a comment mentions them, answers them, or is on a page of theirs, and
//! that the text of a page mentions them (`mentions` and `telling`).
//!
//! A notification is a row of ids. `recipients` alone says what a comment tells each person, and only to
//! somebody who can read its page at that moment, in the transaction that writes it. `notify` alone makes a
//! row, of what `recipients` or `telling` said, and `retell` changes one after its comment says something else. Whoever
//! reads the inbox, or counts it, begins with `inbox_cte!`, which asks the rule for reading once more: a row
//! about a page that its person cannot open any more stays where it is, is neither shown nor counted, and is
//! there again if they are let in again. It goes with its comment, with its page, with its person, and when it
//! is old ([`Db::thin_inboxes`](crate::Db::thin_inboxes)).

mod forget;
mod mark;
mod mentions;
mod notify;
mod read;
mod recipients;
mod retell;
mod telling;
mod thin;

pub(crate) use forget::{Gone, forget};
pub(crate) use mentions::{Begins, Mentions, Since, store_first_mentions, store_mentions};
pub use mentions::{MAY_BE_LET_IN, MENTION_WAITS};
pub use notify::KEPT_OF_ONE;
pub(crate) use notify::{Thinning, notify, tell_anew};
pub(crate) use recipients::{Wrote, recipients};
pub(crate) use retell::retell;
pub use telling::MentionsDue;
pub use thin::{KEPT, KEPT_FOR};
