//! Public links: an address by which anybody reads a page, and what is below it, without an account.
//!
//! - **Whoever opens one is a [`Visitor`]**, and neither a `Principal` nor a `Scope`. Nothing makes one of those
//!   from it, so no function that reads or writes for a member can be called for a visitor.
//! - **Every statement for a visitor begins with `visited_cte!`**, which asks whether the link is good at that
//!   moment, and says which access lists it shows. What is not on one of these is neither named nor counted.
//! - **Somebody answers for every link**: whoever made it or changed it last keeps it, and it works exactly as
//!   long as they could make it. When they lose that right, the link ends for good (`ends.rs`).
//! - **Nothing becomes public without somebody saying so** (`consent.rs`).

mod consent;
mod ends;
mod manage;
mod marks;
mod opened;
mod overview;
mod previews;
mod shown;
mod switch;
mod visitor;

pub(crate) use consent::Publicity;
pub(crate) use ends::{end_dead_links, end_links_of, may_end_links};
pub(crate) use opened::Opened;
pub use previews::StoredPreviews;
pub(crate) use shown::shows_page_cte;
pub use visitor::{Visited, Visitor};
