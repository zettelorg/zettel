//! Comments on pages: threads about a page, and what people say in them.
//!
//! Whoever can open a page reads its comments ([`TO_READ_COMMENTS`]), and a visitor with a public link never
//! does: nothing here takes anything but a [`Scope`](crate::Scope), which a visitor has none of. Stored are ids
//! and words. What somebody is called, and the title of a page that a comment links to, are looked up for each
//! reader as they may know them then.

mod inspect;
mod read;
mod rows;
mod told;
mod write;

pub use inspect::{CommentDamage, DamagedComment, InspectedComments};
pub use read::TO_READ_COMMENTS;
pub(crate) use read::{readable_comments, readable_threads, said_columns, said_in, writers_before};
pub(crate) use rows::{SaidRow, Stored, shown};
