//! Who can read and change which page.
//!
//! This module and [`crate::tree`] are public only so that what no other module calls yet is not dead
//! code. Outside this crate they are of no use: whatever changes something takes a
//! `WorkspaceTx`, which only this crate can open.

mod entries;
mod grants;
mod invite_rights;
mod level;
mod lists;
mod orphans;
mod readers;
mod restrict;
mod spaces;

pub use invite_rights::can_be_accepted;
pub(crate) use invite_rights::prune_page_invites;
pub use level::ReadableLists;
pub(crate) use level::{as_person, as_reader, readable_cte};
pub use lists::PageList;
pub(crate) use lists::{list_in, stored_list};
pub use readers::readers_of;
