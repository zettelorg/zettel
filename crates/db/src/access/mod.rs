//! Who can read and change which page.
//!
//! This module and [`crate::tree`] are public only so that what no other module calls yet is not dead
//! code. Outside this crate they are of no use: whatever changes something takes a
//! `WorkspaceTx`, which only this crate can open.

mod audience;
mod chain;
mod entries;
mod given_spaces;
mod grants;
mod invite_rights;
mod level;
mod lists;
mod orphans;
mod readers;
mod restrict;
mod seen;
mod sharee;
mod space_order;
mod spaces;
mod standing;
mod visits;
mod who_reads;

pub(crate) use audience::people_cte;
pub(crate) use chain::chain_cte;
pub(crate) use given_spaces::{
    drop_empty_private_space, give_private_space, give_up_private_space, open_general, welcome,
};
pub(crate) use grants::share_at_least;
pub(crate) use invite_rights::{can_be_accepted, prune_invites_below, prune_page_invites};
pub use level::ReadableLists;
pub(crate) use level::{
    account, as_assistant_of, as_person, as_reader, for_assistant, goes_everywhere, has_level,
    highest_level, list_of, lists_around, lists_on_the_way, named, names_people, readable_cte,
    readable_level, readable_of,
};
pub use lists::PageList;
pub(crate) use lists::{list_in, stored_list};
pub(crate) use orphans::{held, stamp};
pub(crate) use readers::readers_of;
pub(crate) use seen::{Seen, pages_seen};
pub(crate) use sharee::people_by_words;
pub(crate) use space_order::in_order_of_spaces;
pub(crate) use spaces::space_of;
pub use visits::{Standing, Visit};
pub(crate) use who_reads::ReadBefore;
use who_reads::WhoReads;
