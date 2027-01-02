//! Public links: an address by which anybody reads a page, and what is below it, without an account.
//!
//! - **Whoever opens one is a [`Visitor`]**, and neither a `Principal` nor a `Scope`. Nothing makes one of those
//!   from it, so no function that reads or writes for a member can be called for a visitor.
//! - **Every statement for a visitor begins with `visited_cte!`**, which asks whether the link is good at that
//!   moment, and says which access lists it shows. What is not on one of these is neither named nor counted.
//! - **Somebody answers for every link**: whoever made it or changed it last keeps it, and it works exactly as
//!   long as they could make it. When they lose that right, the link ends for good (`ends.rs`).
//! - **Nothing becomes public without somebody saying so** (`consent.rs`).
//! - **A page has several links**, each with its own address, keeper and end. Only a person at a browser with full
//!   access to the page makes, changes or ends one, or sees its address again (`manage.rs`, `address.rs`).

mod address;
mod change;
mod consent;
mod due;
mod ends;
mod manage;
mod marks;
mod opened;
mod overview;
mod previews;
pub(crate) mod shown;
mod switch;
mod visitor;

pub use address::{
    AskedAddress, ClosedAddress, InspectedAddresses, KeptAddress, LinkPlace, NewAddress,
    OpenAddress, SealedAddress, StoredAddress,
};
pub(crate) use consent::{Publicities, Publicity};
pub(crate) use due::{Ended, LinkEnds};
pub(crate) use ends::{end_dead_links, end_links_of, may_end_links};
pub use manage::LinksOfPage;
pub(crate) use opened::Opened;
pub(crate) use shown::{
    is_public, not_over, public_pages_cte, shown_cte, shows_page_cte, takes_from, visited_cte,
};
pub use visitor::{SettledBlocks, Visited, Visitor};
pub(crate) use visitor::{as_visitor, names_of_people, pages_shown};
